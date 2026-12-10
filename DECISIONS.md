# Decisions

Each entry says what was decided, why, what else was considered, and what
would make us revisit it. Heavy dependencies are justified here, as the
project rules require. Entries go in number order, with the open
questions last. M1's plan reserved D27 to D37 (`docs/design/m1-plan.md`,
section 0), so each of those lands in its place with its slice, and D38
came before some of them. M3's plan reserves D60 to D76 for M3's slices
(`docs/design/m3-plan.md`, section 23), so a number there with no
heading belongs to a slice not yet built (D74 to D76); D69 came from
M3.11, D71 and D80 from M3.14, D72 from M3.15, D73 from M3.16, D77 from M3.8, D78 from the review-fix slice and D79 from the
VA-API stall slice. M4's plan takes D100 upward (`docs/design/m4-plan.md`,
section 13), while M3 keeps D80 to D99. Superseded
entries stay and say so.

Index:

- D1. Rust stable, edition 2024, MSRV 1.95
- D2. FFmpeg through ffmpeg-next, hardware paths over ffmpeg-sys-next
- D3. Hardware decoding never falls back to software silently
- D4. Our own MP4 box parser and injector for spherical metadata
- D5. glam for vectors and quaternions
- D6. Our own exact rational time type
- D7. GUI and GPU stack (for M1)
- D8. Supply chain and no runtime network
- D9. Test tiers and synthetic media
- D10. GPL-3.0-or-later, and reuse of GPL code
- D11. FFmpeg's C enums are read as ints, never as bindgen enums
- D12. FFmpeg's log goes to `tracing`
- D13. What `VideoDecoder` does with a damaged file
- D14. A hardware decoder says why it refused a stream
- D15. MP4 parser limits, damage checks and fuzzing
- D16. `inject` and `Mp4Writer` write atomically
- D17. First-order ambiX in AAC uses the 4.0 layout
- D18. Doctor checks capability, and reads packages only to word fixes
- D19. How `cargo xtask hw-test` reports Tier 2 tests
- D20. Benchmarks repeat, and report median and spread
- D21. The `deny.toml` bans list
- D22. Direct dependencies
- D23. Agent integration: an MCP server and the JSON CLI
- D24. FFmpeg opens only the file Spherecut opened
- D25. Zero-copy decode-to-render is proved in M1, decided before M3
- D26. egui stays, checked against a timeline prototype at the end of M2
- D27. The CLI JSON contract
- D28. Crate layout, rust-version 1.95 and where unsafe may appear
- D29. MediaBackend and frame-exact seek
- D30. Pixel formats and colour defaults
- D31. The render pipeline
- D32. Golden images
- D33. View conventions
- D34. The playback engine
- D35. Audio and A/V sync
- D36. The GUI's dependencies, features and Wayland gaps
- D37. Hardware testing in M1
- D38. Vulkan Video is tested on VA-API's GPU, and skips in FFmpeg's words
- D39. `frame --decoder auto` tries VA-API on the rendering GPU, then software
- D40. The overlay, the settings, the raw view and the smoke run
- D41. The submit gate
- D42. The real-time gate plays as the app does
- D43. A1's MCP layer, schemas and roots
- D44. A1's MCP server: the protocol and its conventions
- D45. A1's roots: how an agent's paths are opened
- D46. A1's analyze and check: what each measures
- D47. The project file: JSON with a schema number
- D48. The project model and `Edit`
- D49. Rendering for export: the output frame, equirect output, the YUV pass and motion blur
- D50. Keyframes and interpolation: Level by default, one scalar spline, Free on SO(3)
- D51. `spherecut render`: the export from the command line, one envelope a line
- D52. The export pipeline: presets, encoders, the MP4 in one last pass, audio cut to the sample, parity floors and the job handle
- D53. The toolkit check: a timeline prototype behind a hidden flag, and its gates
- D54. The reframer's GUI, part 1: the untitled project, the keyed view, the strip and the play span
- D55. The reframer's GUI, part 2: the curve editor, the sphere overview, the Inspector and targets, the export window and its pace
- D56. The app's export and the window: no wait through wgpu, a smaller unit, a device of its own, the viewer first
- D57. Projects for agents: the folder handle, the lock, the history file, and the project tools
- D58. Render jobs: the job table, ids, the queue, cancel and the server's end, the output beneath the write root
- D59. Compare, and projects in look and check: a sequence's frames one way, the render's times
- D60. M3's verification contract
- D61. Crates for M3: camera reads the vendors' bytes, media depends on it, no stitch crate
- D62. Our own trailer reader: a hand-written walker, D15's limits, no telemetry-parser
- D63. The lens model: one canonical distortion under every reading, an inverse that repeats to 1e-12
- D64. Geometry is data: the conventions a camera's files leave open, as values with their status and evidence
- D65. The seam signature and the attribution matrix: the instrument measures what the geometry predicts
- D66. Stitching in the projection pass: an entry point per source kind, the rig in its own bind group, no intermediate equirect
- D67. Frame-locked pairs: a camera's two lenses show only as pairs of one clip time
- D68. Schema 2: each media's source, with the calibration, geometry, tune and gains its render reads
- D69. Export from the pair
- D70. The viewer and the Stitch pane: a camera's pair stitched by default, its lenses one toggle away, each change one undo step
- D71. LRV proxies: a camera's LRV played as two halves of its one stream, on the master's frames, never for export or agents
- D72. Exposure and white balance: the overlap's ratio split between the lenses, one zero-phase track per clip analysed as a job, a new camera project analysed as it opens
- D73. Stitch profiles: a camera's tune kept by its serial in the XDG config, applied by copy with provenance, a default for its new clips
- D77. A slot's 8-bit planes can't be rendered to: RADV's DCC and odin's wrong luma blocks
- D78. An independent check on GitHub's runner
- D79. The VA-API copy path's stall: a shared VM's page-table gate, and draining VCN before each download
- D80. An LRV opened alone: shown flat, no project, its master offered
- D100. M4's maths in a crate of its own, and the IMU read by our own code
- D101. Frames: body, rig, world and display, and the stabilisation rotation
- D102. Gravity fusion: forward and backward, tilt only, trusted adaptively
- D103. Heading from rates, so the horizon holds through flips
- D104. Modes: Off, Lock, Follow heading, Free; one smoothing time per clip
- D105. Sync: the file's exposure times, and Sync from the picture when they fail
- D106. ambiX rotation by the picture's rotation
- D107. The X5's IMU

## D1. Rust stable, edition 2024, MSRV 1.95

*2026-10-22, M0.*

The workspace builds on stable Rust with edition 2024. `rust-version` is
1.88 today, which is what the current crates need (let-chains). The egui
0.37 family needs 1.95, so the workspace moves to 1.95 when the render and
app crates land in M1. Fedora 44 ships Rust 1.95 as an RPM, so this does
not force rustup on Fedora, but the RPM has no rustfmt or clippy, so
`cargo xtask check` on Fedora needs `rustup` or the `rustfmt` and `clippy`
RPMs.

Checked 2026-10-23 at 3d06a2e: `cargo +1.88 build --workspace
--all-targets` builds without warnings and `cargo +1.88 test --workspace`
passes. Rechecked at 2c8d0c0, after the final review's fixes: `cargo +1.88
test --workspace` passes.

*Updated 2026-10-24, M1 slice 3a (the MSRV half of the plan's crate
layout decision):* `rust-version` is **1.95**, from the slice that adds
wgpu and `spherecut-render`. wgpu 30.0.1 itself needs 1.87, but egui 0.37,
which pins it (D7), needs 1.95, so the workspace moves once, with wgpu,
rather than again in slice 7. Fedora 44's RPM is 1.99 (huginn's), not
1.95 as said above, so Fedora still needs no rustup to build. Checked at
4f5f9dd, and again at 2b11aa7 after the slice's first review:
`cargo +1.95 build --workspace --all-targets` builds without warnings and
`cargo +1.95 test --workspace` passes (368 tests, then 377). Rechecked at
0233870, after slice 3b's goldens: both pass, with 389 tests.

*Updated 2026-11-11 (review-fix slice):* the heading said "MSRV 1.88 now
and 1.95 with the GUI"; it was 1.88 until M1 slice 3a brought in wgpu
(c7f02cf, 2026-10-24) and moved it to 1.95, which egui 0.37, the crate
that pins that wgpu (D7), needs (the note above); it has been 1.95
since. From this slice `cargo xtask check` builds every crate and target
with `rust-version`'s toolchain through rustup (`cargo check --workspace
--all-targets --all-features`, in a target directory of its own), with a
control: a scratch crate whose `rust-version` is one minor past it must
be refused. Without rustup or the toolchain the step is skipped and says
so, except under CI, where it fails.

## D2. FFmpeg through ffmpeg-next, hardware paths over ffmpeg-sys-next

*2026-10-22, M0. Research: `docs/research/ffmpeg-bindings.md`.*

`spherecut-media` uses `ffmpeg-next =9.0.0` for demux, decode, encode, mux,
swscale and swresample, and calls `ffmpeg-sys-next =9.0.1` directly for
hardware devices, `get_format` and frame transfer. All raw FFI lives in
`crates/media/src/ffi.rs` behind RAII types (`HwDevice`), each `unsafe`
block with a SAFETY comment. FFmpeg is the system library, linked
dynamically through pkg-config.

Why:

- It builds against every FFmpeg our target distros ship: Ubuntu 24.04 has
  6.1, Fedora 43 has 7.1, Fedora 44 has 8.1, and Arch and Fedora 45 have
  9.0. Checked on 2026-10-23 at 59976e9: against Ubuntu's 6.1.1 every
  Tier 1 test passes. Against a 9.0.2 built here with VA-API, libx264,
  libx265 and libdav1d but no Vulkan, every media, CLI and synth test
  passes except the two in `crates/cli/tests/doctor.rs`, which need
  FFmpeg's Vulkan device. Minimal 7.1 and 9.0.2 builds compile, and 122
  of the 149 Tier 1 tests pass on each. The same 27 fail on both: 21 need
  libx264 or libx265, 2 need audio encoders those builds leave out (Opus,
  Vorbis, FLAC), 3 are doctor tests that need the AV1 and ProRes decoders
  and FFmpeg's Vulkan device, and 1 needs the `lrc` demuxer.
  An 8.1 build was checked in an earlier round, before the M0 fixes.
  *Updated after the final review:* the three tests in
  `crates/media/tests/hw_refusal.rs` decode on FFmpeg's Vulkan device
  too, so they also fail on the 9.0.2 build without Vulkan. Rechecked at
  c2b2753 against that 9.0.2 build: 187 of the 192 Tier 1 tests pass, and
  the 5 that fail are those in `crates/cli/tests/doctor.rs` and
  `hw_refusal.rs`.
- Since 9.0 it binds `hwcontext_vaapi.h`, `hwcontext_vulkan.h` and
  `hwcontext_drm.h`, which later zero-copy work (VA-API to DMA-BUF to
  Vulkan) needs.
- It is maintained (Gyroflow's maintainer is the main author), and Gyroflow
  is a GPL-3.0-or-later reference for the same hardware paths.

Considered: rsmpeg (doesn't build on FFmpeg 9.0, and pulls in `paste`,
which has an unmaintained advisory), ffmpeg-the-third (doesn't bind the
VA-API or Vulkan hwcontext structs), our own bindgen layer (a large build
script to maintain for version detection, with the same result).

Versions are pinned with `=` because ffmpeg-next's minor versions may
break its API. Move to 9.0.1 when it is on crates.io.

**License.** ffmpeg-next and ffmpeg-sys-next are WTFPL. The FSF lists the
WTFPL as GPL-compatible. `deny.toml` allows it for those two crates only,
as a per-crate exception, rather than in the global allow list.

Revisit if: ffmpeg-next stops tracking new FFmpeg releases.

*Updated by D11:* `crates/media/src/hwprobe.rs` (doctor's probes) is a
second FFI module, and C enums are read as ints, never as bindgen enums.

*Updated 2026-10-24, after the FFmpeg 8 break.* The checks above were
made by hand and nothing made them again. 3a8047d (slice 2a, the
same day) built swscale's flags from `sys::SWS_BILINEAR`,
`SWS_ACCURATE_RND` and `SWS_BITEXACT`. FFmpeg 8 made those defines the
`SwsFlags` enum, which ffmpeg-sys-next 9.0.1 binds as a Rust enum with
no bare constants, so the media crate built here on 6.1 (and 7.1) and
didn't compile on Pat's odin and huginn (FFmpeg 8.1.3, RPM Fusion):
`hw-test` stopped at 09342c6. 67fa1fd takes the flags from ffmpeg-next's
`scaling::Flags`, which names them for each version. Checked since:

- At fc329d1 with 67fa1fd reverted (and again at 69e9496), `cargo xtask
  compat`'s clippy (all targets and features, `-D warnings`) fails
  against 8.1 and 9.0.2 with Pat's three errors and passes against 7.1
  and Ubuntu's 6.1.1.
- Against an 8.1.3 built from its tag with what Pat's FFmpeg has that the
  tests use (VA-API and Vulkan with libdrm, libx264, libx265, libdav1d,
  SVT-AV1, Opus, Vorbis and libshaderc; libavcodec 62.28.103, as on
  odin), the Tier 1 tests at 67fa1fd gave 375 passed, 2 failed and 19
  ignored, where 6.1 passes all 377. Both failures were FFmpeg changing
  between 7.0 and 7.1 (D29). On one thread, as hardware decoders run,
  the HEVC decoder's queue of output frames survived the flush after a
  seek, and a frame from before the seek came out after it, as it would
  on Pat's machines, whose hardware decoders run on one thread on 8.1.3.
  It is fixed, with a test that fails on 8.1.3 without the fix. And the
  HEVC decoder no longer fails a picture it can't decode as invalid
  data, but skips it with a warning; the spliced MP4's second keyframe is
  one, and the same frames come out, so that test now expects the event
  only before 7.1. A third, the stop-token test, failed now and then on
  8.1.3 because its decode was quicker than its 40 ms precondition; it
  writes a longer clip where it needs one. At 1771dc8 every Tier 1 test
  passed against 8.1.3 and 6.1, 390 on each with 19 ignored (the
  one-thread test and compat's 12 unit tests are new), and clippy passed
  against the minimal 7.1, 8.1.3, and the 9.0.2 with VA-API, libx264,
  libx265 and libdav1d.
- The review of that work found what else the 7.1 change does. From 8.0
  the decoder flags as corrupt the pictures that refer to one it skipped,
  and Spherecut dropped every corrupt frame as one decoded from
  references a seek skipped: on 8.1.3 a damaged HEVC reference picture
  lost the rest of its GOP without a `Damaged` event, and an exact seek
  into it returned an earlier frame as `Exact` with nothing said. It is
  fixed (1e73826), with a test that fails on 8.1.3 without the fix. On
  7.1.x the decoder neither returns the error nor flags the frames, so
  there such damage is silent (D29). The review also found that a device
  type an FFmpeg was built without (Vulkan, in that 9.0.2) failed with
  ENOMEM, "Cannot allocate memory", rather than `NotBuiltIn`: FFmpeg knows
  every type's name. Fixed in 78b1753, with a test.
- Tier 1 against a 7.1.3 built the same way (libavcodec 61.19.101;
  Fedora 43 has 7.1) failed three tests. A decoder that fails to open in
  `avformat_find_stream_info` clears the channel layout FFmpeg copies
  back to the stream: 6.1 kept the channels in the old `channels` field,
  which 7.0 removed, and 8.1.3 and 9.0.2 put the sample entry's back. So
  probe read bad-audio-config.mp4 as "has no channels" rather than as
  the AAC decoder's refusal, and an object type the decoder doesn't
  implement became damage rather than a warning. A C program calling
  `avformat_find_stream_info` on the file reads 0 channels against 7.1,
  7.1.3 and 8.1 and 2 against 6.1, 8.1.3 and 9.0.2. probe now asks the
  decoder first (6fabd8b, D15), with a unit test that fails without it,
  and generated_media expected the channels cleared on exactly those
  releases (no longer, below). From 6fabd8b every Tier 1 test passes against 8.1.3, 7.1.3
  and 6.1, 395 on each with 19 ignored, and clippy and the link pass
  against the minimal 7.1 and the 9.0.2 with VA-API, libx264, libx265
  and libdav1d.
- Its review found that asking the decoder first went too far. A
  decoder without `AV_CODEC_CAP_CHANNEL_CONF`, such as PCM's, refuses
  any stream without channels (`EINVAL`), so a `sowt` track whose sample
  entry gives none was damage even with no samples, where it had been a
  warning, and the refusal said no more than "has no channels". Only a
  decoder that sets the channels up itself is asked now (D15).
  generated_media's `a_pcm_track_without_channels_is_damage_only_with_samples`
  writes a PCM MOV and sets its channels to 0, with its samples and
  without, and fails without the fix. The review also found
  generated_media's check of the channels gated on libavformat's
  version, which says nothing of which fixes a point release took
  (FFmpeg's fd6dc624be1e, which puts the channels back, is in 8.1.3 and
  9.0.2 but not 8.1.2 or 9.0.1). It now takes 2 channels or none, which
  are FFmpeg's to say, and checks what is probe's: the AAC decoder's
  refusal as the one damage, and the sample format.
- It found compat itself unsafe. Its targets were named by label alone,
  `<root>/<label>`, and one without a stamp was deleted as stale, before
  a build or under `--clean`: with `SPHERECUT_FFMPEG_COMPAT_TARGET_DIR`
  naming the directory that holds the prefixes, each prefix was its own
  target and was deleted. Targets are now `spherecut-compat-<label>`,
  and compat deletes only those with its stamp (below). Its unit tests
  refuse a directory without a stamp, one with a stamp of the old kind
  (no header), a symlink, and a target that is, holds or lies inside a
  prefix, under `--clean` too, and an FFmpeg that changed as its target
  was made ready; each fails without its check. Targets an earlier
  compat made at `compat/<label>` are left as they are: delete them by
  hand.
- It found that compat took a prefix for found once pkg-config read its
  `libavcodec.pc`, though that file's `libdir` or `includedir` could
  lead to another FFmpeg, and that it ran `pkg-config` from `PATH` where
  the build runs `$PKG_CONFIG`. Both are checked now, each with a test
  that fails without its check.
- Its second review found four more gaps. `build-ffmpeg.sh` left a
  prefix whose `make install` failed partway under its final name, with
  libavcodec complete and `libavutil.pc` missing; it now installs into
  `stage-<tag>` beside the prefix and moves the prefix into place only
  once the install is done. compat checked libavcodec alone, though
  ffmpeg-sys-next finds libavutil, libavformat, libswscale,
  libswresample and libavcodec through pkg-config one by one and puts
  libavutil's directory first on the link line, so such a prefix bound
  the system's libavutil; all five are checked now. A target root with
  `..` after a directory not yet made got past the guard and built
  inside the prefix, and a prefix the run didn't name was no guard at
  all; `..` is resolved now, and no target may lie in a directory
  holding FFmpeg's headers. And nothing was checked once the build had
  run, so a prefix that went away during it passed against the system's
  FFmpeg; now the stamp is checked again after it, and so is where the
  build searched for libraries. Each compat check has a unit test that
  fails without it; the staging was checked by hand, with a configure
  and Makefile stubbed to fail at each step.
- The review of the H.264 landing work (D29) found three more in
  compat. Its binding check read ffmpeg-sys-next's build-script output
  from `<target>/debug/build`, where cargo doesn't put it once
  `build.build-dir` or a target triple is set: every build then failed
  that check, and what it bound went unseen. It now reads the
  `build-script-executed` messages cargo prints with
  `--message-format=json-render-diagnostics` (the diagnostics still go
  to stderr as text), from clippy's build as well as the link's,
  wherever cargo ran the script; xtask reads the JSON itself rather than
  take a crate for it. cargo also runs with its build directory set to
  the target, so a `build.build-dir` can't have every FFmpeg's build
  share one, or leave it behind after `--clean`. The libraries compat
  checks were held to the features on the workspace's `ffmpeg-sys-next`
  line by a unit test alone, which a feature turned on anywhere else
  (ffmpeg-next's default features turn on avdevice and avfilter) would
  have passed; every compat run now fails a build that links an FFmpeg
  library pkg-config wasn't asked about, or none of one it was. And the
  module doc said a target inside any FFmpeg's tree is refused, where
  the guard looks only for a directory holding
  `include/libavcodec/avcodec.h` (a source tree has no `include/`); the
  docs say so now, and the error names the directory it found and the
  header file it holds, beside `SPHERECUT_FFMPEG_COMPAT_TARGET_DIR`,
  which it named before.
  `what_the_build_bound_is_found_wherever_cargo_builds` builds a
  stand-in ffmpeg-sys-next with a build directory elsewhere and a target
  triple set, and `the_libraries_checked_are_those_the_build_links`
  fails without its check.
- The review of those fixes found three nits more. That check runs only
  in compat, so a feature turned on in the workspace that bound another
  library (ffmpeg-next's `filter`) passed `cargo test` and
  `cargo xtask check` and failed only a compat run:
  `the_libraries_checked_are_those_the_workspace_binds` now reads the
  features cargo metadata resolves for ffmpeg-sys-next, with every
  feature of the workspace on, and fails unless the libraries they bind
  are those compat checks (it fails with `filter` on). libavresample,
  which ffmpeg-sys-next can bind and FFmpeg 5 dropped, didn't count as
  FFmpeg's, so a build that linked one passed; it counts now, as
  libpostproc does. And a target root with a brace in its path failed
  every build, cargo reading its build directory, which compat sets to
  the target, as a template (`{workspace-root}`); such a target is
  refused now, before anything is made there, and the refusal names
  `SPHERECUT_FFMPEG_COMPAT_TARGET_DIR`. Each has a test that fails
  without its change.
- `gen-media`'s files from 8.1.3 differ from 6.1's only in FFmpeg's
  version strings (`Lavc`, `Lavf`) and the average bitrate in MP4's
  `btrt` box, which 8.1.3 leaves 0: the streams are the same.

`cargo xtask compat` keeps it checked. For each FFmpeg prefix named, or
listed in `SPHERECUT_FFMPEG_COMPAT` (colon-separated), it runs clippy as
`cargo xtask check` runs it, then builds and links the Tier 1 tests and
the binaries without running them: clippy doesn't link, so a function
that `ffi.rs`'s own extern block declares and an FFmpeg no longer
exports would pass it, and fail only where the tests are built, as
`hw-test` builds them on Pat's machines. Each prefix has a target
directory of its own, `spherecut-compat-<label>` (the label is the
prefix's last component) in the directory
`SPHERECUT_FFMPEG_COMPAT_TARGET_DIR` names, or else in
`<target>/compat/`, with line-tables debuginfo and no incremental
state, and cargo's build directory there too. compat checks that
pkg-config (`$PKG_CONFIG` when it is set, as the build runs it) finds
each library ffmpeg-sys-next binds (libavutil, libavformat, libswscale,
libswresample and libavcodec) in that prefix,
and that the library and header each one's `.pc` file names lie inside
the prefix, symlinks resolved, and prints the FFmpeg and libavcodec it
found there. A target
records what it was built against (the versions, and the size and time
of each library's pkg-config file and of `ffversion.h`), and one built
against anything else is deleted first: ffmpeg-sys-next binds again
only when the variables it reads change, so a distro upgrade of `/usr`,
a prefix built again in place or a symlink pointed elsewhere kept the
old bindings and passed under the new version's name. compat deletes
only what it made: a target, stale or under `--clean`, only while it
holds compat's stamp, whose first line says compat wrote it. A
directory there without one is refused and left, and so is a target
directory that is a prefix, holds one or lies inside one, symlinks and
`..` resolved, or that lies inside any directory holding
`include/libavcodec/avcodec.h`, such as a prefix the run doesn't name
(nothing else of an FFmpeg is looked for: an install with its headers
in Debian's and Ubuntu's `include/<triplet>/` or Fedora's
`include/ffmpeg/` is recognised only if its prefix is listed); the
refusal names
`SPHERECUT_FFMPEG_COMPAT_TARGET_DIR`, which puts the targets elsewhere.
Once a
stale target is deleted, compat asks pkg-config again and stops if the
stamp changed, as it would for a prefix whose files are links into the
target. Once the build has run (the link, and the Tier 1 tests), it
asks again and fails the build if the stamp changed, and reads what
ffmpeg-sys-next's build script did in clippy's build and the link's
from cargo's JSON messages: it must have linked libavcodec and searched
for libraries only inside the prefix, and the FFmpeg libraries the
builds linked must be the five pkg-config was asked about (the report's
"binding"). A prefix moved or deleted during a build had
pkg-config find another FFmpeg for it, which passed under the prefix's
name. cargo
runs without `FFMPEG_DIR`, which ffmpeg-sys-next uses before
pkg-config, and without the pkg-config crate's per-target variables
(`HOST_PKG_CONFIG_PATH`, `PKG_CONFIG_PATH_<target>` and the like), which
it takes over the plain ones. `--test PREFIX` runs the Tier 1 and doc
tests against one, with its libraries on `LD_LIBRARY_PATH`. On this
4-CPU machine a prefix takes about 3 minutes (one for clippy, two for
the link) and 1.4 GB of target, and the Tier 1 and doc tests half a
minute more and 1.8 GB in all; with `--clean` only one target exists at
a time.
`cargo xtask check` runs the clippy and the link when the variable is
set and says it skipped them when not, as it is in a fresh checkout:
only the system FFmpeg is checked then. In a throwaway copy of ec3515e
whose `ffi.rs` declares `avcodec_close` (gone from FFmpeg 8), compat
through a prefix symlinked to 7.1 passes; with the symlink pointed at
8.1 and `FFMPEG_DIR` and `HOST_PKG_CONFIG_PATH` naming 7.1, it deletes
the target, clippy passes and the link fails on the undefined symbol.
`scripts/build-ffmpeg.sh TAG DIR` builds a release from its GitHub tag
the way the 8.1.3 above was built, with Khronos Vulkan headers 1.4.354
where the system's are older than 8.1 needs, as Ubuntu 24.04's are. It
passes their include directory to configure too, which 7.1's configure
needs (it test-compiles `vulkan.h` without the package's Cflags). It
installs into `DIR/stage-TAG` and moves the prefix into place once
`make install` is done, so a failed install leaves no prefix.

*Updated in M1 slice 6.* The audio crate's ALSA bindings broke compat's
link against 8.1.3: alsa-sys's pkg-config puts the system's library
directory (`/usr/lib/x86_64-linux-gnu`) on the linker's search path,
and in playback's test binaries, which depend on audio and media, it
came ahead of ffmpeg-sys-next's prefix, so they linked Ubuntu's FFmpeg
6.1 against 8.1.3's headers and failed on `avcodec_get_supported_config`
(a library with every symbol would have linked without a word, and the
tests run against the wrong FFmpeg). compat now runs every build with
the prefix's library directories as rustc's own `-L` flags
(`CARGO_ENCODED_RUSTFLAGS`, ahead of the caller's flags; rustflags in
cargo's config files don't apply under compat), which rustc searches
before a build script's, and the link fails unless every test
executable and binary loads each FFmpeg library it needs from the
prefix, as `ldd` resolves them with the prefix's libraries on the
loader's path. Its test runs the check on xtask's own test binary,
which links the FFmpeg it was built against: it passes for `/` and
fails for an empty directory, naming libavcodec.

## D3. Hardware decoding never falls back to software silently

*2026-10-23, M0.*

When a caller asks `VideoDecoder` for a hardware device, the `get_format`
callback refuses every format except the device's, and every frame is
checked to have come from the device. If the device can't decode the
stream, the caller gets an error with the reason. Callers choose the
fallback: the app will fall back to software with a visible notice, and
Tier 2 tests fail.

Why: the hardware survey on huginn showed `ffmpeg -hwaccel vaapi`
"succeeding" by quietly decoding on the CPU, because Fedora's Mesa VA-API
driver ships without H.264 and HEVC. A test that only checks for decoded
frames would have passed. The project rules say Tier 2 must never pass
silently.

Software decoding lets libavcodec choose the thread count (frame
threading). libavcodec's default is one thread, which is several times
slower at 5.7K. A hardware decoder keeps that default.

*Extended by D14:* the error now says why the device refused the stream
(`MediaError::HwUnsupported`), and doctor's probes use the same check.

*Updated 2026-10-24 by D30:* the backend's `Fallback::Software` is that
fallback, with a warning and a `FellBack` event before the next frame;
any other failure on the device is `MediaError::HwFailed`, never damage.

*Updated 2026-10-31 by D52 (M2.5):* the export decodes as `frame
--decoder auto` does, on VA-API going on in software, and its report and
`spherecut render`'s result say where the frames were decoded and the
first fallback, with its code. An encoder falls back the same way, in
the open: `auto` restarts in software when VA-API's encoder fails in its
first second, and the result's `fallback` says so.

## D4. Our own MP4 box parser and injector for spherical metadata

*2026-10-22, M0.*

`spherecut-media::mp4` parses ISO-BMFF boxes, and `spherical` reads
Spherical Video V1 (the XML `uuid` box), V2 (`st3d`, `sv3d` and its
children) and `SA3D` from the file's own boxes. `inject` writes V2 and
SA3D into the first video and audio sample entries after FFmpeg has
muxed, and fixes ancestor box sizes and `stco`/`co64` chunk offsets.

Why: FFmpeg's demuxer exposes spherical metadata differently across
6.1 to 9.x, doesn't expose V1 XML, and doesn't tell us which boxes were
present. FFmpeg's MP4 muxer writes `st3d`/`sv3d` only with
`-strict unofficial` and doesn't write `SA3D`. Export has to write all of
them and the prompt requires re-parsing to validate. One parser for
reading, injecting and validating keeps those consistent. Camera-specific
boxes (Insta360 trailer, GoPro `udta`, DJI metadata) also need it.

Validation: FFmpeg 6.1's `ffprobe` reads our injected boxes back as side
data `spherical: equirectangular` and `stereo3d: 2D`.

*Updated by D15 and D16:* this entry used to say the parser was fuzzed.
At the time it was tested with 2000 byte flips of one file plus
truncations. D15 has the parser's limits, its damage checks and the
fuzzing now in place; D16 has inject's checks and atomic writes.

*Updated by D52 (M2.4):* the export's last pass is our own as well. One
rewrite of the muxer's file (`inject::rewrite_into` with `Finish`) adds
V2 and `SA3D`, the Spherical Video V1 `uuid` beside V2, removes the
video's identity edit, and puts the moov first with every chunk offset
moved, as faststart would; the export reads the result back with the
same parser before it is put in place.

*Updated 2026-11-11 (review-fix slice):* reading back with our own
parser alone validated our boxes against our own reading of them
(F123): a box FFmpeg reads otherwise, or gives up on, passed. The
export now reads the file a second time through FFmpeg's own demuxer,
`probe::demuxer_view`, which opens the header alone under probe's
confinement (`ffi::open_header`, without `avformat_find_stream_info`)
and returns each stream's spherical side data and channel layout with
the log. Its checks are `ffmpeg_sphere`, `ffmpeg_ambix` and
`ffmpeg_log` (D52). The validation above becomes a test: the 360
export test reads the file through `demuxer_view`, and copies with one
box renamed `free` or one field changed fail the check that names them
(`SA3D` version 1 or a reordered channel map, `svhd` version 1, `st3d`
gone, `sv3d` and the V1 `uuid` both gone); a copy that loses only
`sv3d`, or only the V1 `uuid`, still passes, since FFmpeg takes the
sphere from the other.

## D5. glam for vectors and quaternions

*2026-10-22, M0. Research: `docs/research/gpu-ui-stack.md` §8.*

glam 0.34. `DQuat` (f64) for orientation in the model and stabilization
math, `Quat`/`Vec3` (f32) at the GPU boundary. Rotation convention:
`world = q * view` (ARCHITECTURE.md).

Considered: nalgebra, which is heavier and generic. Add it later only in
the crate that needs real linear algebra (lens calibration, M3), if any.

## D6. Our own exact rational time type

*2026-10-22, M0.*

`spherecut_core::time::{Rational, Time, FrameRate}`: i64/i64 reduced, with
i128 intermediates, checked arithmetic and explicit rounding when
converting to a stream's timebase. Considered: num-rational, whose
`Ratio<i64>` overflows on intermediate products unless every call site uses
the `Checked*` traits, and which hasn't been released since 2024.

*Updated by D27:* `Rational` serializes as the text `"n/d"` (`"n"` for an
integer) and parses from it with `FromStr`, `Time` as `{"exact",
"seconds"}`, and `FrameTime` (a `Time` and, when known, its frame index)
joins them.
ron used to write a frame rate as `(60000,1001)`; it now writes
`"60000/1001"`, and the old form is refused.

## D7. GUI and GPU stack (for M1)

*2026-10-22, decided ahead of M1. Research: `docs/research/gpu-ui-stack.md`.*

- wgpu 30.0.1 with only the Vulkan backend in shipped builds. lavapipe for
  headless tests.
- eframe, egui, egui-wgpu and egui_kittest 0.37.0 (these need wgpu 30 and
  winit 0.30.13).
- Docking with **egui_tiles 0.18.0**, not egui_dock: egui_dock has no
  release for egui 0.37 on crates.io, and `deny.toml` rejects git
  dependencies. egui_tiles has no floating windows. Revisit when egui_dock
  0.22 is published, if floating panels are wanted.
- Decoded frames are uploaded as one texture per plane (R8 + RG8, or R16 +
  RG16 for 10-bit) and converted to RGB in WGSL. This runs on lavapipe,
  RADV and ANV, and matches the only DMA-BUF import wgpu 30 has
  (single-plane).
- wgpu and egui-wgpu move together: adopt wgpu 31 only with the egui release
  that moves to it.

*Updated by D25 and D26:* zero-copy import of VA-API frames is proved in
M1 and decided before M3, and egui is checked against a timeline
prototype at the end of M2, with Qt/QML as the fallback.

*Updated by D31:* 10-bit planes upload as `R16Uint` or `Rg16Uint` and
an ingest pass turns them into `R16Float` or `Rg16Float`, since 16-bit
normalized formats aren't renderable without optional features and the
mip pass renders; 8-bit planes stay `R8Unorm` and `Rg8Unorm`. wgpu is
built with only its Vulkan backend and WGSL front end.

## D8. Supply chain and no runtime network

*2026-10-22, M0.*

`cargo deny` and `cargo audit` run in `cargo xtask check`. `deny.toml`:

- licenses: a GPL-compatible allow list, plus the WTFPL exception in D2;
- bans: HTTP clients (`reqwest`, `hyper`, `ureq`, `isahc`, `curl`) and
  webview crates (`wry`, `tauri`, `webkit2gtk`), so a dependency can't
  quietly add network access or a webview (*updated by D21*, which adds
  more HTTP clients and the TLS stacks);
- sources: crates.io only; unknown registries and git sources are denied.

The app makes no network requests. `spherecut doctor` prints the exact
`dnf`/`pacman` command for a problem; it never runs package managers or
downloads anything.

*Updated by D23:* `deny.toml` covers Rust crates only, not what the
system FFmpeg can do. M1 shuts FFmpeg's network protocols and nested
opens, and bans `std::net`'s TCP and UDP types with clippy.

*Updated by D24*, which does that: FFmpeg gets only the `file` protocol,
the MP4/MOV and Matroska demuxers and no nested opens, clippy forbids
`std::net`'s TCP and UDP types, and Tier 1 tests run probe and doctor
under strace and fail on any `AF_INET` or `AF_INET6` socket.

*Superseded in part by D18:* doctor still never installs or changes
anything and downloads nothing, but on Fedora it makes one read-only
`rpm -q` query to word its fixes. `cargo xtask hw-test` also runs `rpm -q`
in its prerequisite check.

*Updated 2026-11-11 (review-fix slice):* `cargo xtask check` runs, in
order: rustfmt, clippy with `-D warnings` and its network controls,
rustdoc with `-D warnings` over every crate (intra-doc links and HTML,
a bin's private items too) and its controls, the MSRV build (D1) and
its control, the FFmpeg builds in `SPHERECUT_FFMPEG_COMPAT` (D2), Tier
1, the doc tests, cargo-deny and its network bans' controls, and
cargo-audit. Each control is a scratch crate made to fail its gate,
and a control that passes fails the check (D32). The licence allow
list now holds only what the Linux graph uses (GPL-3.0-or-later, MIT,
Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause,
BSD-3-Clause, ISC, Zlib, Unicode-3.0), and `unused-allowed-license` is
`warn`, so an entry nothing uses shows and goes; GPL-3.0,
LGPL-2.1-or-later, LGPL-3.0-or-later, MIT-0, Unicode-DFS-2016, BSL-1.0,
CC0-1.0 and MPL-2.0 left the list, unused. A licence a new dependency
brings is added with its reason here.

## D9. Test tiers and synthetic media

*2026-10-22, M0.*

- Tier 1 runs anywhere, including this GPU-less cloud VM, with lavapipe for
  GPU work once it exists. *Updated:* lavapipe is needed already, because
  `crates/cli/tests/doctor.rs` runs doctor with the Vulkan loader limited
  to it (D18), and `crates/media/tests/hw_refusal.rs` checks that
  `VideoDecoder` turns streams down on it (D14).
- Tier 2 tests are `#[ignore = "tier2: ..."]` and call
  `spherecut_testkit::tier2::require_*`, which panic with a `TIER2-SKIP:`
  marker when hardware or samples are missing. `cargo xtask hw-test` runs
  them with `--ignored` and counts that marker as "skipped" with its reason.
  So a missing GPU is never a pass and never a mystery failure.
  *Updated by D19:* when this was written, hw-test could drop tests whose
  binary never ran (review B1), so the last sentence did not hold. D19 has
  the reporting rules that make it hold now.
- Test media is generated, not committed. `cargo xtask gen-media` renders
  patterns with known geometry (axis markers with letters, a 16-bit frame
  code, a moving marker) and encodes them with libx264/libx265
  single-threaded, so the pattern frames are reproducible. Lossless
  variants allow bit-exact round-trip checks. Tier 1 therefore needs an
  FFmpeg with libx264 and libx265 (on Fedora, RPM Fusion's `ffmpeg`, not
  `ffmpeg-free`). With doctor's checks (D18) it also needs libdav1d and an
  FFmpeg built with Vulkan.
- Determinism: a given build renders the same bytes on every run.
  Agreement across machines is expected but not guaranteed, because the
  pattern code uses libm trigonometry, and it has not been checked. Two
  full `gen-media` runs on the fix/writers branch gave byte-identical
  output (sha256 over all 19 files). Rechecked 2026-10-23 at 6b309fb: two
  more runs gave byte-identical output over all 22 files (12 clips, 9 bad
  files and `MANIFEST.md`), the same bytes as `test-media/`.
- `spherecut_synth::media::write` writes through `Mp4Writer` (D16), so a
  clip at its final name is always complete. The Tier 2 clip cache
  (`CARGO_TARGET_TMPDIR/tier2-media-v2`) relies on that. A killed run can
  leave hidden `.spherecut-*.tmp` files.
- Real camera samples stay outside the repo (`samples/` is gitignored) and
  are only used by Tier 2 tests.

*Updated 2026-11-01 (M3.0):* Tier 2 is now two kinds (M3 plan 4.4).
Tier 2h is the above: hardware, real time and the GUI, under hw-test
only. Tier 2c tests need Pat's samples and the CPU only, so agents run
them in the cloud while they implement, with `SPHERECUT_TIER2` unset:
`SPHERECUT_SAMPLES=<folder> cargo test -p <crate> --test <file> -- --ignored <name>`.
They are still `#[ignore = "tier2: ..."]`, and hw-test runs them with
the rest. They gate on
`spherecut_testkit::tier2::require_samples_cpu`, which needs only
`SPHERECUT_SAMPLES` and skips with the marker when it is unset or names
no folder; `require_samples_dir` and `require_sample` call
`require_hw_run` first, so they stay Tier 2h's. `testkit::samples::role`
finds a take through the new gate, by the checked-in
`crates/testkit/samples-roles.toml` (roles to the camera's file numbers,
such as `tripod_seam` for clip 8's file 008), since nothing parses Pat's
NOTES.txt.

## D10. GPL-3.0-or-later, and reuse of GPL code

*2026-10-22, M0.*

The project is GPL-3.0-or-later. GPL-3.0-compatible code may be reused with
attribution in the file header, notably Gyroflow (GPL-3.0-or-later) for
FFmpeg hardware paths and lens/IMU math. Closed vendor SDKs (for example
the Insta360 Media SDK) are not used, at build time or run time.

## D11. FFmpeg's C enums are read as ints, never as bindgen enums

*2026-10-23, M0. Updates D2.*

FFmpeg's C enums (pixel and sample formats, colour fields, media types,
codec ids, hardware device types) never become bindgen's Rust enums. A
Rust enum may hold only the values in the headers ffmpeg-sys-next was
generated from, and a newer libavutil at run time can hand back others,
such as a new pixel format. Making a Rust enum from such a value is
undefined behaviour. So `ffi.rs` declares the FFmpeg functions that take
or return these enums with the `c_int` the C ABI passes, and reads enum
fields as ints.

The rule covers ffmpeg-next's own accessors that build these enums from C
fields: `Context::id()` (which `Decoder::video` calls), `medium()` on
`Opened`, `Context` and `Parameters`, and `Frame::format()`, which
`frame::Video::data()` also calls. The decode and probe paths use
`ffi::open_video_decoder`, `ffi::media_type`, `ffi::plane` and
`ffi::frame_format` instead.

The same goes for strings. ffmpeg-next's dictionary iterator makes a
`&str` of each key and value without checking that it is UTF-8, and
FFmpeg copies tags as the file has them. So `probe` reads metadata with
`ffi::dict_entries`, which turns bytes that aren't UTF-8 into U+FFFD
(review C2). `ff::format::input` and `input_with_interrupt` unwrap the
path as UTF-8 and panic on any other Linux file name. So `probe` and
`VideoDecoder` open files with `ffi::open_input`, which gives FFmpeg the
path's bytes as they are (review C1). Refusing such names with
`MediaError::Open` was considered, but FFmpeg reads those files fine.

FFI lives in two modules: `ffi.rs` and, for doctor's probes,
`hwprobe.rs`. The workspace denies `unsafe_op_in_unsafe_fn` and
`clippy::undocumented_unsafe_blocks`, so each `unsafe` block has a SAFETY
comment.

Why: the M0 review (S3) found `transmute` from a `c_int` into
`AVPixelFormat` and `AVSampleFormat`.

Considered: checking each value against the enum's `*_NB` count before
converting. The count also comes from the build headers, so a valid value
from a newer FFmpeg would still be refused.

Not covered yet: the encode paths (`Mp4Writer`, and doctor's encode and
decode probes) still call `Encoder::video`, `Encoder::audio`,
`Opened::video` and `Frame::data_mut`. There the codec is chosen by name
and the frame formats are set by us, so the enums only hold values we
chose. `Mp4Writer`'s check of the audio encoder's sample formats reads
the runtime FFmpeg's list as ints (`ffi::sample_formats`): through
`avcodec_get_supported_config` on FFmpeg 7.1 and later, and
`AVCodec.sample_fmts` before that. `crates/media/build.rs` tells the two
apart from ffmpeg-sys-next's version flags. Some tests
(`generated_media.rs`, `writers.rs`, the `hwprobe` unit tests, the `ffi`
plane tests) call `Decoder::video`, `Decoder::audio`, `Opened::video`,
`Encoder::video`, `Frame::format`, `Frame::data` and `Frame::data_mut`.

## D12. FFmpeg's log goes to `tracing`

*2026-10-23, M0.*

`spherecut_media::init()` installs an `av_log` callback that sends each
line of FFmpeg's log to `tracing` under the target `ffmpeg`, as one event
that starts with the `[hevc @ 0x...]` prefix of the context that logged
it. FFmpeg formats the text; the prefix is made from the context's
`AVClass` as FFmpeg makes it. FFmpeg may log one line in several calls
(only the first names the context) and several lines in one call, so
each thread keeps the line it has started until a call ends it with
`\n` or `\r`, and gives every line of a call that call's prefix. A line
takes the most severe level among its calls. Error and worse map to
error, warning to warn, info to info, verbose to debug, and FFmpeg's
debug and trace to trace. A panic in the callback is caught and the
message dropped. FFmpeg's own level is set to the most verbose level the
subscriber accepts for `ffmpeg`, so messages nobody would see are never
formatted; a subscriber installed after `init()` calls
`sync_ffmpeg_log_level()`.

The CLI's default filter is `warn,ffmpeg=off`, and `SPHERECUT_LOG` adds
EnvFilter directives to it (README, Logging). FFmpeg's messages are off by
default because doctor's device checks make FFmpeg log errors that are
expected.

Why: before this, `init()` set FFmpeg's level to fatal, so its
explanations were lost (the review's minor on errors and logging). Each
call was later sent as its own event, so "Audio object type 0 is not
implemented" came out in two pieces, the second without its `[aac]`, and
the second line of a message started at column 0 in probe's report.

## D13. What `VideoDecoder` does with a damaged file

*2026-10-23, M0.*

- Only a clean end of file ends the stream with `None`. A read error, a
  cancelled read (`open_cancellable`) or a cut ends it with
  `MediaError::Decode`, after the frames that could still be decoded.
- A cut is found when the file ends before samples that the demuxer's
  index lists for the decoded stream, which is how a moov-first MP4 or MOV
  looks when it is cut. Matroska cuts and most fragmented-MP4 cuts end
  cleanly, with only an FFmpeg warning.
- A packet the demuxer flags corrupt is held back until the next read. If
  that read fails, the packet was part of the failure and is dropped
  rather than decoded.
- Other streams are discarded (`AVDISCARD_ALL`), so damage in them doesn't
  end the decoded one.
- A packet read as invalid data is skipped with a warning and counted
  (`skipped_packets`): the demuxer can resync after one, and later frames
  keep their timestamps. 100 in a row (`MAX_UNREADABLE_IN_A_ROW`) is an
  error.

Why: the M0 review (S4) found that ffmpeg-next's `packets()` iterator
ends on any read error except invalid data, which it skips silently, so an
EIO mid-file looked like a clean end.

Limits: the invalid-data skip has no test, and Matroska and fragmented-MP4
cuts are not detected.

*Updated 2026-10-24 by D29:* a seek clears a read failure, a cut and the
end of the stream, so a seek back into the good part of a truncated file
decodes again; a hardware refusal stays. The cancel flag is for shutdown
only: seeks stop through generation tokens instead.

*Updated 2026-10-24, against FFmpeg 8.1.3 (D2, D29):* from 7.1 the HEVC
decoder skips a picture whose slice header or frame start it can't
decode without returning an error, and from 8.0 it treats the pictures
that refer to it as damaged, where 6.1 decoded them from what it had.
`VideoDecoder::open` doesn't ask for corrupt frames
(`AV_CODEC_FLAG_OUTPUT_CORRUPT`), and without that flag 8.x refuses
those pictures: a reference picture that is missing or corrupt is
invalid data to `add_candidate_ref`, `hevc_frame_start` drops the
picture, and `decode_nal_unit` skips it with the same "Skipping invalid
undecodable NALU" warning, up to the next IRAP picture. So there such
damage loses those frames and `next_frame` returns no error. The
backend's decoder asks for corrupt frames, so FFmpeg decodes those
pictures and flags them corrupt, and for HEVC the backend says the first
of them after a good frame as a `Damaged` event and drops the rest
(D29). H.264's flag says only where decoding recovered, not damage, and
the backend hands those frames out, and takes the I-frame decoding
starts from for good, flagged or not (D29). On 7.1.x the HEVC damage is
silent on both.

*Updated 2026-10-28, M1 slice 4's review:* a Matroska file shorter
than its Segment says is cut. `VideoDecoder` reads the Segment's start
and size as probe does (`probe::matroska_segment_of`), and a file that
ends before the Segment's end ends the stream with the cut, so a seek
or a count past a Matroska cut is `Truncated`, never the last frame
returned as the one asked for. Still not detected: a Matroska file
whose Segment's size is unknown (a live recording), and a fragmented
MP4 cut between fragments, which reads as a shorter file. The
backend's `next_frame` also says a failed read as a `Damaged` event
with its cause, once: before the first frame decoded after it, or
before the error when none is (D29), so that a caller that only plays
on learns where the damage was and why. Tested in
`crates/synth/tests/seek.rs` (a cut clip, as H.264 and HEVC MP4 and as
Matroska) and `crates/cli/tests/frame.rs` (frames past a Matroska cut,
and a frame a cut lost, are refused).

## D14. A hardware decoder says why it refused a stream

*2026-10-23, M0. Extends D3.*

When the device can't decode a stream, `VideoDecoder` returns
`MediaError::HwUnsupported { path, kind, refusal }` with a `HwRefusal`:

- `NotOffered`: FFmpeg never offered the device's pixel format, so this
  FFmpeg has no hardware decoder for the format or profile. This is also
  the answer when no decoder for the codec can use the device at all,
  and when a decoder gave software frames without asking for a format.
- `Withdrawn`: FFmpeg offered it, then setting up its hardware decoder
  failed: the driver can't decode this profile.

The error comes from `open` when no decoder for the codec can use the
device, and otherwise from `next_frame`. Once `next_frame` has returned
it, every later call returns it again and decodes nothing. FFmpeg's HEVC
decoder would otherwise go on in software after the refusal (review
C12).

With a device, `ffi::open_video_decoder` doesn't take FFmpeg's default
decoder for the codec. It takes the first one whose hardware configs
offer `hw_device_ctx` for the device's type. Like `avcodec_find_decoder`,
it takes an experimental decoder only when no other one fits. FFmpeg's
default for AV1 is libdav1d, which has no hardware configs: it ignored
the device and decoded in software (review C13).

`ffi::attach_hw_device` installs the `get_format` callback. In the codec
context's `opaque` (unused by FFmpeg) it keeps the device format in the
low 24 bits, plus flags that describe the latest call. Asked: FFmpeg has
called it at all. Taken: the latest call offered the device format and
we took it. Withdrawn: the latest call lacked the format, and the call
before took it with no device frame since. That is how FFmpeg asks again
when its hardware decoder fails to start. Decoded: a frame has come out
on the device since the format was taken, which `VideoDecoder` notes
(`ffi::note_device_frame`). A list without the format at any other time,
such as after a new SPS, is `NotOffered`, and a call that takes the
format again clears the refusal (review C16). `ffi::hw_refusal` reads
the flags. Doctor's probes (`hwprobe.rs`) use the same callback and
flags. The Tier 2 Vulkan test skips when there is no render node, when
FFmpeg has no Vulkan device or no encoder to make its clip, or on
`HwUnsupported`; any other error fails it. *Updated by D38:* the Vulkan
tests no longer need a render node, run on the GPU behind it if there is
one, skip when FFmpeg's only Vulkan devices run on the CPU, and give the
device and FFmpeg's own words when they skip.

*Updated 2026-10-24 by D30:* through the backend, a refusal at open
falls back as `Refused(refusal)`, and one after frames came out as
`Failed`; any other error on the device is `HwFailed`, sticky in the same
way.

Limit: a new SPS whose format has no hardware decoder, arriving after
the format was taken and before the first device frame, reads as
`Withdrawn`, not `NotOffered`.

Why: without this the caller got FFmpeg's "Operation not permitted". That
is error code -1, from the `AV_PIX_FMT_NONE` (-1) our callback returns
when it refuses to fall back to software, and it says nothing about the
cause. huginn's first report skipped its Vulkan test with that message.

## D15. MP4 parser limits, damage checks and fuzzing

*2026-10-23, M0. Updates D4.*

Limits, so a hostile file costs bounded time and memory:

- Nesting deeper than 32 levels (`MAX_DEPTH`) is skipped with a warning.
- Parsing stops after 250 000 boxes (`MAX_BOXES`).
- At most 32 warnings are listed; the rest are counted ("N more problems
  not listed").
- A `moov` larger than 256 MiB is not parsed, with a warning.
- Top-level `mdat`, `free`, `skip` and `wide` are never read. Other
  top-level boxes are read only when each is at most 64 KiB and their
  total stays under 1 MiB.
- Leaf payloads over 1 MiB are not kept, except the sample tables (`stts`,
  `ctts`, `stss`, `stsz`, `stz2`, `stsc`, `stco`, `co64`; `ctts` and `stss`
  since M3.0, so a B-frame track with a `ctts` over 1 MiB is now timed from
  it) and a payload that starts with a
  `tkhd` (a renamed `trak`, below), which the 256 MiB `moov` limit
  bounds.

Damage, which `spherecut probe` fails on (`Mp4Tree::damage()`):

- every warning from the box parser. One is a box below the top level
  whose 32-bit size is 0, unless it and everything after it in its parent
  are zero bytes. ISO/IEC 14496-12 and QuickTime allow size 0 only for the
  last top-level box. Below that it runs the box to the end of its parent,
  so FFmpeg reads the boxes after it as its payload: a zeroed `hvcC` or
  `st3d` size loses the `sv3d` after it, an `stsd` size the sample
  tables, a `trak` size the tracks after it, all with exit 0 before. A
  parent's last box with size 0 loses nothing, but it breaks the same
  rule, and none of the healthy files in the sweeps has one, so it counts
  too. Only boxes the parser reads are checked: `moov`, and the small
  top-level containers it loads, such as `udta` and `meta`. Fragments
  (`moof`, `traf`) are not read;
- no `moov` box, unless the file is item-based (a top-level `meta`) or the
  cut box may have been `moov`;
- a top-level box cut off by the end of the file, including a file that
  ends inside a box header when the bytes there agree with a header;
- a video sample entry under a `soun` handler, or audio under `vide`;
  other handlers (`pict`, `auxv`) are not checked;
- sample tables that disagree with each other, or chunks outside the file
  or the `mdat` ranges;
- a video or audio `trak` that FFmpeg reads as another kind of stream;
- a box type that is not printable ASCII where only registered types
  belong: in `moov`, `trak`, `mdia`, `minf`, `stbl`, `stsd`, `edts`,
  `dinf`, `mvex`, `tref`, the video and audio sample entries we know,
  `sv3d` and `proj`. FFmpeg skips such a box, so a `trak` whose type
  reads `\xd1rak` loses its stream silently, and a zeroed `elst` moves the
  track's start time. Four zero bytes are allowed only as the type of
  QuickTime's terminator: the last box in a sample entry, with nothing but
  zero bytes after its header. `inject` keeps a terminator last when it
  adds boxes to an entry: that is the only place it is allowed, and as
  eight zero bytes it has size 0 and hides what follows from FFmpeg. Any
  other box of that type is a header zeroed with the rest of
  its box, which FFmpeg skips with what it holds. An audio `trak` whose
  type, or size and type, were zeroed loses its stream, and an `sv3d`,
  which FFmpeg writes last in the entry, loses the projection. A zeroed
  size makes a box run to the end of its parent, so zeroing the size and
  type of the `st3d` or `colr` before an `sv3d` loses it too. A last box
  over 1 MiB, whose payload is not kept, is not taken for a terminator.
  `udta`, `meta` and `ilst` are not checked, because `©nam` and the like
  are normal there;
- a child of `moov` whose type is printable but not `trak` and whose
  payload starts with a `tkhd` box: a `trak` renamed to `Trak`, ``tr`k``
  or `free`, which FFmpeg skips with its stream just as it skips
  `\xd1rak`. 28 of the 32 one-bit flips of `trak` are still printable.
  FFmpeg-written and Pat's X5 tracks start with `tkhd`. A renamed `mdia`,
  `minf` or `stbl` needs no check of its own, because the track then has
  none, which is damage already. `free` and `skip` count too, although
  they mark space for readers to skip: a track a tool dropped in place by
  retyping it looks the same as a damaged one, so such a file fails
  `probe` and `inject` refuses it, rather than a stream going missing
  without a word. No such file turned up in the sweeps;
- an `sv3d` in a sample entry that FFmpeg's `mov_read_sv3d` ignores. It
  reads the boxes in one order and gives up on the whole `sv3d` at the
  first it doesn't find there: `svhd` first, of version 0; then `proj`;
  in `proj`, `prhd` first, of version 0 and 24 bytes, since it reads the
  pose and no more; then a projection box, of version 0 for `equi` and
  `cbmp`, and a `cbmp` of layout 0. It says no more than "Missing
  projection box" or the like in its log, so a `proj` renamed to `qroj`
  loses the projection. A projection box FFmpeg does not know, such as
  `mshp`, is not damage;
- a child of a sample entry whose type is printable but not `sv3d` and
  whose payload starts with an `svhd` box, which only `sv3d` holds: an
  `sv3d` renamed to `rv3d` or `sv3D`, which FFmpeg skips with the
  projection, logging nothing. 27 of the 32 one-bit flips of `sv3d` are
  still printable;
- a `mvhd` or `mdhd` timescale of 0, or too large for a signed 32-bit
  number, which FFmpeg replaces with 1, so every time is wrong;
- a video or audio stream FFmpeg could not set up, when its track has
  samples and its sample entry is a codec FFmpeg reads (the entries we
  know, except the encrypted `encv` and `enca`). Like FFmpeg's own check,
  that is no codec, no frame size, no sample rate or channels, or no pixel
  or sample format although FFmpeg has a decoder (the one
  `avcodec_find_decoder` picks for the codec id, read as an int). Usually
  the `avcC` or `hvcC` is damaged. With any other sample entry, such as an
  unknown `zzzz`, or in a track with no samples, where FFmpeg may have had
  too little to go on, the stream is a warning instead: it may be a real
  codec this FFmpeg lacks;
- a video or audio stream whose decoder will not open with its codec
  parameters. Those can look complete when the codec setup is not: the
  MOV demuxer takes the channel count from the sample entry and the AAC
  decoder sets the sample format before it refuses an `esds` with a
  reserved sample rate. So probe opens each such decoder, as a player
  would, on one thread (`avcodec_parameters_to_context` and
  `avcodec_open2` through ffmpeg-next). Opening decodes nothing, and
  probing Pat's X5 files took no measurably longer. A refusal that says
  FFmpeg lacks a feature (`ENOSYS`, `AVERROR_PATCHWELCOME`, or
  `AVERROR_EXPERIMENTAL` for a decoder this build does not enable) is a
  warning, as is a codec with no decoder in this build; any other
  refusal is damage, whatever the container. A decoder that sets the
  channels up itself (`AV_CODEC_CAP_CHANNEL_CONF`, as AAC's does) and
  fails to open in `avformat_find_stream_info` also clears the stream's
  channels from FFmpeg 7.0, until 8.1.3 and 9.0.2 put the sample entry's
  back (6.1 kept them in the old `channels` field), so an audio stream
  with no channels is judged by such a decoder first: only one that
  opens leaves "has no channels" as the reason (D2). Any other decoder,
  such as PCM's, refuses a stream without channels (`EINVAL`), which
  says only that it has none, so it isn't asked: "has no channels" is
  the reason, and damage only with samples, as above.

A file FFmpeg reads as MOV/MP4 is checked even when its first box type is
unknown; that box alone is a warning, not damage. Matroska is checked
only against its Segment length, and the report says so (`structure`).
A file with no video or audio stream also fails `probe`.

*Updated by D24:* other containers used to be checked not at all, with
`structure: none`. Now they aren't opened: `probe` fails on them with
the container's name, before FFmpeg's demuxer for it runs.

What FFmpeg logs at warning or error level while `probe` runs goes into
the report's `ffmpeg_log` (each line once, with a count, at most 32), even
though the CLI's log hides FFmpeg (D12). It often says what FFmpeg could
not read. It is not damage and not a warning, because healthy files can
have some: FFmpeg says "timescale not set" for cover art. When `probe`
fails, the log goes with the error (`ProbeError.ffmpeg_log`), because
for a file FFmpeg cannot open it is often the only explanation ("moov
atom not found"). The CLI prints it under the error, and its JSON error
object is `{"path", "error", "ffmpeg_log"}`.

Not found without decoding: damage in `mdat`, and damage in `moov` that
leaves the structure consistent, such as changed sample sizes or times
(`stts`, `ctts`, `elst`), chunk offsets that still point into `mdat`,
bits of a parameter set, or a box other than those above renamed to
another printable type, such as `edts`, `mvhd`, which leaves FFmpeg
without the movie's timescale and display matrix, or `st3d`, which loses
the stereo mode. Bytes of `mdat` that no chunk uses are not counted as
damage.

Fuzzing, with proptest, in `mp4::tests::fuzz`, under overflow checks:
structure-aware random box trees (containers, `stsd` and sample entries,
`uuid`, 32-bit, 64-bit and size-0 headers) must parse exactly; byte flips
and cuts of them must never panic; damaged and extreme sample tables must
never panic; consistent tables must never be damage; every cut must be an
error or damage. Each parse must take under 1 s and stay within bounds on
boxes, kept bytes and depth. Separate tests nest 20 000 and 200 000 levels
(under 2 s each, under 64 MiB peak growth), make 4000 edits to a `moov`
FFmpeg wrote, of which at least 3000 must be found
(`crates/synth/tests/generated_media.rs`), and run `spherecut probe` on
200 000 levels (`crates/cli/tests/probe.rs`). `write_bad_files` makes one
file for each kind of `moov` damage FFmpeg opens without complaint: chunk
offsets, a `trak` type that is not text and one that still is, an `mdhd`
timescale, a video codec configuration, an AAC setup and a `proj` type.

Why: the M0 review found unbounded recursion and quadratic memory in the
parser (B2), `probe` exiting 0 on corrupt and truncated MP4s (S1), and
that the parser was not fuzzed as D4 said. The final review (C6) found
files that still probed clean: a renamed `trak`, a zero `mdhd` timescale
and a damaged `hvcC`. The review of those fixes found more: an `esds`
whose AAC object type FFmpeg cannot open, which left every field of the
stream set, and printable renames (`Trak`, `qroj`, `wvhd`) that lose a
stream or the projection. The next review found an `sv3d` whose type, or
size and type, were zeroed, which passed as QuickTime's terminator, and
an `sv3d` renamed to `rv3d`.

*Updated 2026-11-01 (M3.2, D62):* camera's Insta360 trailer reader keeps
the same rule, that a hostile file costs bounded time and memory, with
limits of its own (`camera::insta360::limits`):

- a trailer of at most the file, and at most 1 GiB (`MAX_TRAILER`),
  whatever its tail says; Pat's X5 files have 10 MB to 13 MB;
- an index of at most 256 slots (`MAX_SLOTS`), one for each id a slot
  can name, so that no trailer is refused for the id of a record it
  lists (slot k lists record k, and an app-trimmed file's TimeMap,
  record 128, would need 129); the X5 writes 31, the X6 59, and the
  reader holds the slots on the stack, 2.5 KiB;
- a metadata record of at most 1 MiB (`MAX_METADATA`), the X5's being
  about 4 KB, and a string in it of at most 4 KiB (`MAX_STRING`), the
  longest, V6's calibration string, being 518 bytes (`parse_metadata`,
  M3.2's unit (b));
- at most 64 lens profiles of each kind in field 145, polynomials and
  fields of view (`MAX_PROFILES`), the X5 listing 6 of each: an item
  can be 2 bytes where what it is kept as takes 48, so a 1 MiB field
  would otherwise keep half a million. The 65th is `TooLarge` in
  `Part::Field(145)` at its key, told from a string over `MAX_STRING`
  there by its limit;
- a record of at most what `read_record`'s caller asks for, and in
  `verify_companion` an exposure record (4) of at most its `max`,
  compared 64 KiB of each file at a time. Records over it, or empty in
  both files, are paired by name only (`Pairing::NameOnly`, saying why)
  and not read. media passes both its `MAX_EXPOSURE`, 64 MiB, four
  million frames, so that probe, which reads record 4 to count its
  items, and `verify_companion` share one limit; Pat's longest is
  30 KB.

Each is checked before anything is allocated for it, and a size over
it is `CameraError::TooLarge` at the byte that states it (in
`verify_companion`, a pairing by name only); a trailer too
small for its index is `CameraError::TooSmall` at the same byte, the
tail's size. A record whose slot runs into the index or past the file
is listed in `Trailer::skipped`, counted and never followed. The
reader reads the tail, the index and the records' footers, a few
hundred bytes whatever the file's size, and every error names its part
and its byte, an I/O error the tail, the index or the record it was
reading. Its properties run 100,000 cases (M3 plan 5.5,
`crates/camera/tests/trailer.rs`): a trailer cut at every point, four
ways, is no trailer or the exact error at its byte; arbitrary bytes,
damaged trailers among them, never panic, and whatever trailer comes
back is checked against the bytes themselves. At 100,000 cases they
take 1.4 s and 0.9 s in a debug build on the cloud box (4 Xeon cores,
camera at opt-level 2).

*Updated 2026-11-11 (review-fix slice):* the `sv3d` check above now
follows the order in which FFmpeg reads the boxes (F124). It used to
ask only that `svhd`, `proj` and `prhd` be there, so an `sv3d` with
`proj` before `svhd`, the projection before `prhd`, or an `svhd` of
version 1 passed, though FFmpeg 6.1.1 ignores each. It reads the same
in 7.1, 8.1 and 9.0.2. `generated_media.rs`'s
`ffmpeg_and_the_damage_check_agree_on_sv3d_layouts` builds each such
`sv3d`, a `proj` with only its header and a 28-byte `prhd` among them,
and checks that FFmpeg's own demuxer gives the stream no sphere and
that the check names it. A mesh FFmpeg ignores too but isn't named, and
the writer's own `sv3d` is neither. Our reader of `sv3d` stays lenient
and the check is what tells. The export's `sa3d` check also wants what
FFmpeg 6.1 takes (D52).

*Updated 2026-11-11 (review-fix slice):* what the 256 MiB `moov` limit
costs in memory (F132). The parser reads the whole `moov` payload into
one buffer, up to 256 MiB, and copies each leaf it keeps out of it: the
sample tables whatever their size, and others up to 1 MiB. A hostile
`moov` made of sample tables is held twice while it is parsed, so
probe's peak is about 512 MiB, bounded but twice the limit; that
matters for the GUI, which probes in its own process. `inject` holds
more: the parsed tree, its own copy of `moov`'s bytes, a copy for each
placing pass, and a tree and a copy for each re-reading of the edited
`moov` to find its chunk tables, so a few times the `moov` at its peak.
It reads only Spherecut's own muxer's output (`encode.rs`), never a
file a user hands it, so no hostile `moov` reaches it. Keeping the
sample tables as ranges into the one buffer would bring probe's peak to
the limit; nothing does that yet.

*Updated 2026-12-02 by D73 (M3.16):* camera's stitch profile store
(`camera::profile`) keeps the same rule, that a hostile file costs
bounded time and memory, with limits of its own: a profile's file of at
most 1 MiB (`MAX_BYTES`), opened through `core::fs::open_regular`,
which never waits on what the path names (a FIFO, a folder or a device
is `NotAFile`) and refuses a larger file by its size before anything is
allocated for its bytes (`TooLarge`), and read to at most `MAX_BYTES`
and one byte more where the caller opened it (`read`); a profile's
name of 1 to 100 bytes (`MAX_NAME_BYTES`), its file's stem, and a
`default` mark of at most 101 bytes, a name and its newline; and a camera
folder's name of at most 255 bytes, Linux's `NAME_MAX`, escaped one to
one from the camera's make, model and serial, strings of up to 4 KiB
each by the trailer's `MAX_STRING` above, so a camera whose folder's
name would be longer has no folder (`NoFolder`), never a cut one. Each
refusal is a `ProfileError` whose words quote no file text.

## D16. `inject` and `Mp4Writer` write atomically

*2026-10-23, M0. Updates D4.*

Both write a temporary file next to the output and rename it into place:

- The name is `.spherecut-<16 random hex digits>.tmp`, so any legal output
  name works. It is created with `create_new`; a taken name is skipped for
  another, up to 16 tries.
- A replaced output keeps its permission bits (the new file is 0600 until
  they are set), but not its owner, ACLs or extended attributes.
- The file is flushed to disk (`sync_all`) before the rename, and removed
  on an error or a panic.
- A symlinked output is written through: the file it finally names is
  replaced and the link kept. A dangling link creates its target.
- Only a regular file at the output is replaced. A directory, pipe,
  device or socket there is refused before any work, and again just
  before the rename: a rename over a pipe or `/dev/null` would replace
  the node instead of writing to it. Writing to a pipe or `/dev/null`
  (say, `render -o /dev/null` for a benchmark) would need its own
  non-atomic path that opens the node and writes it in place.

`inject` also refuses an output that is the input under any name (same
device and inode, so hard links and symlinks too), two edits for one
track, and fragmented MP4 (top-level `moof`, `sidx`, `ssix` or `mfra`, or
`mvex` in `moov`), whose offsets it does not shift. It refuses input that
did not parse cleanly (anything in `Mp4Tree::damage`, which includes the
parser's warnings), because a partial parse can miss the `mdat` after
`moov` and leave every chunk offset unshifted. For the same reason it
refuses when its re-read of the edited `moov` warns, for example when
the edits take it past `MAX_BOXES`. It copies exactly the parsed
lengths, so the output can't outgrow the input.

`Mp4Writer` always writes MP4, through a `StreamIo` on our own file handle,
and looks up both encoders before touching the disk. `finish()` renames the
file into place; `finish_with_edits()` goes through `inject`. Audio input
is planar f32 only, and an encoder that doesn't take it (libopus, for
example) is refused with a clear error.

Why: the M0 review (S2) found that `inject` with the same input and
output grew the file until the disk was full.

*Updated by D23:* the CLI will refuse an existing output unless
`--overwrite` is given (PLAN M1), and `spherecut mcp` refuses an output
whose last component is a symlink. The write-through above then applies
only to the library and to the CLI with `--overwrite`.

*Updated in M1 slice 4*, for `spherecut frame`, the first command that
writes:

- The temporary file is `spherecut_core::fs::TempFile`, moved from
  `inject`, which uses it as before, as `Mp4Writer` does. It publishes
  two ways. `persist_replace` is the rename above. `persist_new`
  publishes only if nothing is at the output, not even a dangling link:
  it flushes the file, then `link(2)`s it to the output's name, which
  fails with `EEXIST` whatever turned up there since the check, and
  removes the temporary name. That error is `AlreadyExists` and leaves
  what is there alone. On a filesystem without hard links (`EPERM` on
  FAT, `EOPNOTSUPP` or `ENOSYS` on some network filesystems; any other
  refusal of the link too) it creates the output with `create_new`
  (`O_CREAT | O_EXCL`), copies the file into it and flushes it, and
  removes the output again if the copy fails. The link call is a
  parameter of a private twin of `persist_new`, so a unit test makes it
  refuse. A temporary file it couldn't remove is a `tracing` warning,
  and the copy a debug line (D22).
- **frame without `--overwrite`** refuses anything at the output before
  any work, before probe even: a regular file or a link to one (even a
  dangling link, which the library would write through) is
  `output_exists`; a directory, pipe, socket or device there, or a link
  to one, is `not_a_file` (exit 1 both), and so is a name that can only
  be a directory's (ending in `/` or `/.`), with or without
  `--overwrite`, whether or not it exists. It then writes next to the
  output and publishes with `persist_new`, so a file that appears at the output while the frame
  renders is kept, and the run fails with `output_exists` saying so.
  Debug builds have a switch, `SPHERECUT_DEBUG_FRAME_RACE`, that writes
  the output just before the publish, which `crates/cli/tests/frame.rs`
  uses to lose that race on purpose; release builds don't have it.
- **With `--overwrite`**, links are followed as above, a regular file is
  replaced by `persist_replace`, and anything else is `not_a_file`, as
  before.
- A failed or interrupted run leaves neither an output nor a temporary
  file: the first Ctrl+C stops the work and the temporary file is
  dropped (D27). Only a second Ctrl+C, which kills the process at once,
  can leave a `.spherecut-….tmp` beside the output. That holds from the
  first byte: frame installs its SIGINT handler after the output checks
  and before it makes the temporary file (slice 4's review found it the
  other way round, leaving a moment in which the first Ctrl+C killed
  the process with the file made).

Why the link: a check and then a rename can't refuse an existing output
atomically, since a file can appear between them and the rename would
replace it. `link(2)` fails if the name exists, never replaces it, and
gives the name to a file that is already whole. `renameat2` with
`RENAME_NOREPLACE` does the same in one step, and since A2 (its review)
`persist_new` tries it first, through rustix (core forbids `unsafe`,
D28), and links only where the filesystem refuses the flag: on one
without either, the copy is the only way, and a server killed during it
leaves part of the file at the output. Why frame doesn't write through a link without
`--overwrite`: a link at the output is something there, and writing
through it replaces the file it names, which is what `--overwrite`
asks for.

*Updated in M2.4* (M2 plan section 8.6, amendment 2 item 10), for the
export, which leaves a temporary file behind when it is killed and is
the first writer that cleans up after others:

- **Every `TempFile` holds an exclusive `flock`** on its descriptor for
  its life (std's `File::lock`, taken right after the `create_new`).
  The kernel lets go of it when the process dies, however it dies.
  Where the filesystem has no locks (some network ones) the file goes
  without, at a debug line.
- **`fs::sweep_temp_files(dir, SWEEP_AGE)`** removes a file in `dir`
  only when its name is ours (`is_temp_name`), it is a regular file
  opened with `O_NOFOLLOW | O_NONBLOCK` (so never through a link, nor
  waiting on a pipe given our name), its lock can be taken at once, it
  was last written more than `SWEEP_AGE` (60 s; 10 s from D58) ago, and the name still
  names the inode locked. Anything else is left, including a file it
  can't lock for any reason, so a filesystem without locks is never
  swept. An export sweeps its output's folder before it starts and logs
  each file it removed.
- A writer that meets the sweep's lock in the moment between its
  `create_new` and its own lock waits for it (the sweep holds it only
  to look); the age rule covers that moment too.

Tests: `fs::tests::a_sweep_takes_only_old_temp_files_that_nothing_holds`
(a locked file ten minutes old stays, an unlocked one goes, a fresh
one, another program's, a link and a pipe stay; without the lock the
test fails), and `crates/export/tests/files.rs`: two exports into one
folder both succeed, a `frame`'s temporary file beside an export
survives it, and a SIGKILLed writer's file (a child process, the test
binary run again) stays while it lives and is swept by the next export.

Why a lock and an age: a name and an age alone would take the file of a
slow writer that hasn't written for a minute (the export's first file,
read whole during the last pass, is one), and a lock alone would take a
file in the moment before its writer locks it. Why not a pid in the
name: pids come round again, and a file from another machine on a
shared folder has a pid that means nothing here.

*Updated 2026-11-12 (M3.9's unit (a)):* after each publish
(`persist_replace`, and `persist_new` by rename, link or copy) the
output's folder is flushed too (`fsync` on the folder, opened
`O_DIRECTORY`), so that a crash just after a save leaves the new name
and not only the new bytes (the project review's F033). The file
itself was already flushed before it was published. It is best effort:
`EINVAL`, `EOPNOTSUPP` and `ENOSYS` pass (a filesystem without `fsync`
on a folder, as some FUSE and network ones are), as do `EBADF` (one
that won't sync a folder opened only for reading) and `EACCES` and
`EPERM` (a folder that may be written but not opened, mode 0300 say),
each at a debug line, since none says the name is lost, only that this
folder can't be asked. Anything else (`EIO`, `ENOSPC`, `EDQUOT`) is the
publish's error, though the file is in place by then; the writer says
so and the temporary name is gone. The sync is a parameter of
`persist_replace`'s and `persist_new`'s crate-private twins, which
`fs::tests::publish_syncs_its_folder` counts. Also from M3.9: a
`ProjectFolder::create` that published by the copy takes its identity
from the copy (F032), so a save after it isn't refused as changed on
disk.

*Updated 2026-11-13 (M3.9's fix round):* `ProjectFolder::save` and
`create`, the window's and agents' project saves, are the exception to
the note above, where a failed folder sync is the publish's error (the
M3.9 review's R3). The crate-private twins (`publish_replace_with`,
`publish_new` and `publish_new_with`) tell such a failed sync
(`PublishError::NotFlushed`, with the file's metadata, taken before the
rename or link) from a publish that put nothing in place, and `save` and
`create` take the file's identity and write its history all the same,
returning the sync's error as `Saved::flush_error`, which the window
shows as a warning and the agent's `project`, `edit` and `undo` as
`not_flushed`; so the next save isn't refused as changed on disk, and an
agent doesn't make its edit twice. `persist_replace` and `persist_new`,
which exports, `frame` and `file::save` use, still return the sync's
error as the publish's.

## D17. First-order ambiX in AAC uses the 4.0 layout

*2026-10-23, M0.*

Four-channel ambiX audio is encoded as AAC with FFmpeg's default
four-channel layout, 4.0 (channel configuration 4, no PCE). The `SA3D` box
that `inject` adds marks the track as ambiX. In MP4 the muxer writes no
`chnl` or `chan` box for AAC, and `ffprobe` 6.1.1 reports
`channel_layout=4.0`.

Why: FFmpeg's native AAC encoder refuses the ambisonic and unspecified
four-channel layouts (EINVAL, "Unsupported channel layout"; seen on 6.1,
8.1 and 9.0.2). AAC can only name speaker positions. Quad needs a PCE, and
3.1 low-passes the fourth channel as LFE. 4.0 keeps the W, Y, Z, X order,
which the synth writers test checks channel by channel. Google's spatial
audio RFC puts no requirement on the AAC channel configuration.

Cost: FFmpeg's mov demuxer reads our `SA3D` as "ambisonic 1", but
`avformat_find_stream_info` then replaces it with the AAC decoder's 4.0,
so players that ignore `SA3D` play it as 4.0 surround.

*Updated 2026-11-11 (review-fix slice):* the export's `ffmpeg_ambix`
check (D52, F123) reads the header alone (`ffi::open_header`), before
`avformat_find_stream_info`, so that it sees the demuxer's "ambisonic
1" and not the decoder's 4.0; that is still so on FFmpeg 6.1.1, 7.1.3,
8.1.3 and 9.0.2. A file whose `SA3D` FFmpeg ignores keeps the layout
the demuxer gave the AAC stream before it, "4 channels", which fails
the check.

Revisit for M2/M6: Opus with channel mapping family 2 (ffprobe 6.1 reports
"ambisonic 1" for it in MP4). It needs packed-float audio in `Mp4Writer`
and a check that YouTube accepts it.

*Updated by D52 (M2.4):* the export encodes ambiX this way at 384 kb/s,
without intensity stereo or noise substitution (`aac_is=0`,
`aac_pns=0`), and a test plays a tone on each channel through it and
finds them in order. Opus stays out of M2: it isn't copied, since how
its pre-skip and an edit list combine is unverified, and the encode is
AAC. The revisit moves to M6.

## D18. Doctor checks capability, and reads packages only to word fixes

*2026-10-23, M0. Supersedes part of D8.*

A device that opens can still be useless: Fedora's Mesa VA-API driver
opens with H.264 and HEVC turned off, and FFmpeg's Vulkan device opens on
llvmpipe. So `spherecut doctor`:

- decodes one embedded 256×256 frame each of H.264 High, HEVC Main, HEVC
  Main 10 and AV1 Main in software, on VA-API and on FFmpeg's Vulkan
  device, never falling back to software, and requires the hardware
  picture to match the software decode bit for bit;
- encodes one frame with `h264_vaapi`, `hevc_vaapi` (8 and 10-bit) and
  `av1_vaapi`, and decodes it back;
- lists the Vulkan devices FFmpeg sees (through `AVVulkanDeviceContext`)
  and flags CPU devices as having no GPU acceleration.

Whether something works comes only from those checks, never from which
packages are installed. On Fedora, doctor makes one read-only `rpm -q`
query for a fixed list of packages (RPM Fusion release packages,
`ffmpeg-free`, the Mesa VA-API and Vulkan drivers, the Intel media
driver). The answer only chooses "install" or "swap" wording and whether
RPM Fusion must be enabled first. Doctor never installs or changes
anything.

Fixes are exact `dnf` or `pacman` commands where a package fixes the
problem, on Fedora and Arch. Other problems get the fix that applies
(`usermod -aG render`, GPU passthrough, `MESA_VK_DEVICE_SELECT`), and
other distros get the package named in words. A fix is lines for people:
a command may be followed by three spaces and a note (`sudo dnf install
mesa-va-drivers-freeworld   (RPM Fusion free)`), so the command is what
comes before them, and a line with no command is a sentence
(`docs/cli-json.md`, D27). Doctor exits 1 only on an
error: no H.264, HEVC, ProRes or AAC decoder, or nothing that decodes
AV1. `--json` keeps its old keys and adds `gpu`, `vulkan_devices`,
`decode_checks` and `encode_checks`.

Every decoder and encoder in doctor's tables that this FFmpeg lacks gets
its own issue, naming the codec, with the FFmpeg fix, except that an
FFmpeg built without VA-API gets one issue for that instead of one per
VA-API encoder. Each failed check has a fault: `ffmpeg` (the build left it
out, or FFmpeg's own software decode failed or came out in the wrong
format), `driver` (the driver or hardware refuses it) or `wrong_output`
(it runs and the picture or the read-back differs). A refusal, by the
build or by the driver, falls back to the CPU (D3); wrong output does not.
A driver with wrong output gives no error, so doctor says its wrong
pictures would be used and suggests a newer driver. That makes VA-API
wrong output a warning, and Vulkan Video wrong output a warning when
VA-API can't decode at least one of those formats, since Vulkan's pictures
are then the ones used. Otherwise a Vulkan Video decode problem is a note,
because VA-API is the first hardware decoder.

`cargo xtask hw-test`'s prerequisite check still runs `rpm -q` for
`ffmpeg-free`, `mesa-va-drivers` and `mesa-va-drivers-freeworld`, and
judges Fedora by those packages.

Why: the M0 review (S6) found that doctor only checked that a device
opened. It caught Fedora's codec-stripped VA-API driver only through an
`rpm -q` guess, so the same problem with Intel drivers or on Arch went
unnoticed, and it reported lavapipe as a working Vulkan device. The review
also found that D8's "never runs package managers" was not true.

*Updated by D27:* `doctor --json` prints its report, with the keys
above, as the `result` of a `spherecut.doctor/1` document. An issue of
severity error makes `ok` false, with the code `doctor_errors`, and still
exits 1; a command line that doesn't parse exits 2.

*Updated 2026-11-11 (review-fix slice):* "a Vulkan Video decode problem
is a note, because VA-API is the first hardware decoder" holds only on an
integrated GPU (F125). On a discrete GPU the player prefers Vulkan Video
(D34), since VA-API's frames are copied out of video memory there: on
odin's RX 7600, VA-API played 5.7K 8-bit at 28 fps unthrottled and
dropped 33 frames in 20 s, 409 at 5.7K 10-bit and 445 at 8K, while
Vulkan Video dropped none at 5.7K (`docs/perf.md`'s playback tables:
only Vulkan Video plays 5.7K in real time there). So when FFmpeg's
Vulkan device is a discrete GPU, a format that Vulkan Video can't decode,
or decodes wrongly, and that VA-API decodes in its place makes the issue
a warning, whose impact says that VA-API's frames are copied out of
video memory, which drops frames at 5.7K and up. The rest is as before:
VA-API unable for every format is a note (VA-API's own issue is the
warning), and Vulkan Video's wrong output where VA-API can't decode is a
warning. On an integrated GPU nothing changed, word for word. Doctor
judges the GPU by FFmpeg's Vulkan device and the player by wgpu's
adapter, so on a machine with two GPUs the two can differ.

## D19. How `cargo xtask hw-test` reports Tier 2 tests

*2026-10-23, M0. Makes D9's "never a pass and never a mystery failure"
hold.*

1. It reads package names from `cargo test --no-run
   --message-format=json-render-diagnostics`.
2. It lists the Tier 2 tests with `cargo test [--release] -- --ignored
   --list`.
3. It runs them with `--no-fail-fast` and `--test-threads=1`; `--quick`
   adds `--skip bench_`.

Every listed test is reported exactly once: passed, FAIL with its output,
skipped with the `TIER2-SKIP:` reason, left out by `--quick`, or did not
run. A test is named `<binary>::<test>`, or `<package>/<binary>::<test>`
when two packages have a test binary of that name. List and run results
are matched by the binary's executable path.

Each test binary's exit is judged on its own, so a skip in one binary
can't hide another's crash. A binary that did not finish, exited
abnormally after its tests finished, or failed with no failing test fails
the run. Before libtest's summary, a bare `ok` printed by a library does
not count as a pass.

hw-test exits 1 when a build prerequisite is missing, the build fails, the
listing fails or finds no test binaries or no Tier 2 tests, a test fails
or does not run, a binary fails as above, or cargo fails for a reason
nothing explains. Skips alone exit 0. The report is written either way.

It runs cargo with `CARGO_TERM_VERBOSE=false`, `CARGO_TERM_QUIET=false`,
`CARGO_TERM_COLOR=never`, `CARGO_TERM_PROGRESS_WHEN=never` and
`RUST_TEST_NOCAPTURE=0`, and passes libtest `--format pretty`, so the
user's cargo settings don't change what it reads. `--samples` is made
absolute, since cargo runs integration tests from the package directory,
and reaches the tests byte for byte (as do `SPHERECUT_BENCH_OUT` and the
other variables), never as a lossy UTF-8 copy. A samples path that is
not valid UTF-8 is used like any other: the samples tests open files
through `probe::probe` and `VideoDecoder::open`, which give FFmpeg the
path's bytes (`ffi::open_input`). The report name gets `-dirty` only for
changes outside `hw-reports/`.

Why: the M0 review found that hw-test silently dropped Tier 2 tests (B1)
and that a relative `--samples` tested nothing while the report said the
samples were present (S5).

*Updated by D37* (M1 slice 5): the report gains "Power profile",
"Render nodes", "Perf clips" and "Tier 1 on this machine", and a Tier 1
failure or a perf clip that can't be made fails the run. `--list`
prints the Tier 2 tests and stops.

## D20. Benchmarks repeat, and report median and spread

*2026-10-23, M0.*

`spherecut_testkit::bench::measure` runs the measurement once to warm up,
then `SPHERECUT_BENCH_RUNS` times (default 3), and records the median,
minimum, maximum and run count. The hw-test report shows Median, Range,
Runs and Spread ((max − min) / median), and marks a spread over 10% as
**unstable**. Details: `docs/perf.md`.

Why: huginn's first report used single runs. VA-API decode of the
synthetic 5760×2880 clip gave 109.96 fps in one run and 67.30 fps in the
next, on an idle GPU.

*Updated by D37* (M1 slice 5): a row named "… per second" is one run's
seconds (the playback benchmarks), with Runs counting the seconds and
Range the slowest and the fastest; its spread says how even playback
was, not how busy the machine was.

*Updated 2026-11-11 (review-fix slice):* `docs/PROMPT.md:127` asks for
criterion benchmarks on hot paths. This harness and the Tier 2
end-to-end benchmarks (decode, upload, playback, export) stand in for
them, because criterion brings a tree of crates of its own (its
plotting and statistics), against the rule of no new crates without a
reason that outweighs it, and the numbers PROMPT asks for are whole
paths on Pat's machines, which a micro-benchmark doesn't give. The cost
is no regression signal for the CPU's hot paths between hardware runs:
CPU benchmarks of the fit's hot paths (the seam signature's candidate,
about 70 ms) come with M3.6, through `testkit::bench`, tracked in
`docs/perf.md`. The deviation was recorded only in the M1 plan
(`docs/design/m1-plan.md`, its dependency list) until now.

## D21. The `deny.toml` bans list

*2026-10-23, M0. Updates D8.*

Banned: the HTTP clients `reqwest`, `hyper`, `ureq`, `isahc`, `curl`,
`minreq` and `attohttpc`; the TLS stacks `rustls`, `native-tls` and
`openssl`, all with the reason "no network access at runtime"; the
webview crates `wry`, `tauri` and `webkit2gtk`; and the JavaScript
engines `v8`, `deno_core`, `boa_engine`, `rquickjs`, `quick-js` and
`mozjs`. A JavaScript toolchain (npm and the like) can't come in through
Cargo, so only the engines can be banned here. `multiple-versions` warns,
wildcard versions are denied, and yanked crates are denied.

Revisit if: a dependency we need pulls in one of these without using the
network; add a narrow exception with the reason.

*Updated by D23:* a crate can add a network transport without pulling a
banned crate (rmcp's HTTP server feature is one), so a crate with such
features gets a `[[bans.features]]` allow list when it is added.

*Updated by D36:* `[[bans.features]]` also keeps eframe's `accesskit`
and `links`, winit's `wayland-csd-adwaita` and egui_kittest's `eframe`
off, and the graph is Linux's only.

## D22. Direct dependencies

*2026-10-23, M0.*

The heavy ones have their own entries (FFmpeg bindings D2, glam D5). The
rest, with the versions in `Cargo.lock`:

| Crate | Used by | Why |
|---|---|---|
| anyhow 1.0.104 | cli, xtask | Error context at the program edges; libraries use `thiserror` |
| ash 0.38.0 (std) | render | Vulkan's own calls that wgpu-hal doesn't make (slice 5b): in `render::dmabuf`, asking the driver which DRM format modifiers it has for a format and whether it imports an image with one from a DMA-BUF, and how large (`vkGetPhysicalDeviceFormatProperties2`, `vkGetPhysicalDeviceImageFormatProperties2`), through the instance wgpu-hal opened; in `render::vkshare` (path B), the shared device's extensions, features and queues, and the copier's command buffers, barriers, image-to-buffer copies, timeline semaphore and buffers. Pinned with `=` to the version wgpu-hal 30.0.1 uses, so that its types are wgpu-hal's; default features off, so no loader of its own. Already in the tree through wgpu-hal, so it adds no crate |
| bytemuck 1.25.2 (derive) | render | The `#[repr(C)]` uniforms as bytes for `Queue::write_buffer`, and timestamps read back, with no `unsafe`: its derives compile under `forbid(unsafe_code)` (D31) |
| clap 4.6.7 (derive) | cli, xtask | Argument parsing with generated help and errors, for two binaries with subcommands |
| cpal 0.18.2 (pulseaudio) | audio | The audio output (D35): the PulseAudio protocol host, pure Rust, which reaches PipeWire through pipewire-pulse, and ALSA, which cpal always builds on Linux and which links libasound (so its headers are a build prerequisite). Default features off; a `[[bans.features]]` allow list keeps `pipewire`, `jack`, `realtime` and the browser hosts off. On Linux it brings `alsa`, `alsa-sys`, `pulseaudio` and its `byteorder`, `enum-primitive-derive`, `mio`, `thiserror` 1 and the `futures` crates, and `dasp_sample` for its sample conversions |
| eframe 0.37.0 (wgpu_no_default_features, wayland, x11, default_fonts, persistence, clipboard) | app | The GUI's window, event loop and persistence (D7, D36), on render's own device through egui-wgpu's `WgpuSetup::Existing` (D31). Default features off: no `accesskit` (zbus advisories), `links`, `system_fonts` or `glow`, which `[[bans.features]]` keep off. It brings egui-winit, winit, arboard and smithay-clipboard (the clipboard), ron for its storage, and the Wayland and X11 client crates |
| egui 0.37.0 | app | The immediate-mode UI (D7, D26). Its own `accesskit` dependency is the data types only, with no zbus. It brings epaint, emath, ecolor, epaint_default_fonts (the fonts' licence exception, D36) and, inside epaint, vello_cpu, skrifa and harfrust for text |
| egui-wgpu 0.37.0 | app | egui's renderer on wgpu, and the paint callback the viewer draws through (D36). Default features off |
| egui_tiles 0.18.0 | app | The tiles: the viewer beside the Info, Doctor and Files tabs, saved by eframe's persistence (D7: egui_dock has no release for egui 0.37) |
| image 0.25.10 (png only) | render; app, agent (dev) | `Image::to_png` and `from_png`: 8- and 16-bit RGB PNGs for `spherecut frame`, look's PNGs and the goldens; agent's tests decode look's PNGs with it. Its default features are off, so it brings no other codec and no rayon, and a `[[bans.features]]` allow list in `deny.toml` keeps it that way. It pulls `png`, `fdeflate`, `flate2`, `miniz_oxide`, `crc32fast`, `simd-adler32` and `adler2` for PNG, and, unconditionally, `moxcms` and `pxfm` (its colour-management code and the maths under it, BSD-3-Clause OR Apache-2.0), `num-traits` and `byteorder-lite` |
| libc 0.2.191 | cli, media | `sigaction(2)` for `spherecut frame`'s SIGINT handler, in `cli::interrupt`, one of the binary's two FFI modules (D28): the handler only stores to an atomic. `_exit(2)` in `cli::exit`, the other, for `spherecut mcp` when a call is stuck (D44). In media's `ffi`, `mmap`, `madvise` and `munmap` for the download pool's buffers on huge pages (D30). It was already in the tree through ffmpeg-sys-next, ffmpeg-next, wgpu-hal and parking_lot_core, so it adds no crate |
| pollster 1.0.1 | render | Blocks on wgpu's few futures (enumerating adapters, the device, error scopes) in headless code, without an async runtime |
| rustix 1.1.6 (std, fs, stdio) | agent, cli, core | `openat2` below a root, a directory read through its descriptor (A1's roots, D43), and `spherecut mcp`'s stdout guard: the protocol's copy of fd 1 (`fcntl_dupfd_cloexec`) and fd 1 pointed at stderr (`dup2_stdout`); in core (M2.4), the temporary-file sweep's `O_NOFOLLOW` and `O_NONBLOCK` and `statvfs` for an export's free space (D16), all without `unsafe`. Pinned with `=` to the version already in the tree through tempfile and the Wayland crates, so it adds no crate; 1.1.6 since 2026-11-11 (from 1.1.5), for RUSTSEC-2026-0486 in rustix's xattr functions, which nothing here calls |
| serde 1.0.229 (derive) | core, sphere, media, render, cli, agent, camera | Serializable time types, `Projection`, the probe and doctor reports, the CLI's JSON envelope (D27), and the agent's requests |
| serde_json 1.0.154 (float_roundtrip) | cli, agent, core, camera; render (dev) | `--json` output, through the `contract` module (D27), the MCP server's messages, schemas and results (D43, D44), and the project file (D47), whose floats `float_roundtrip` reads back bit for bit. core's tests round-trip `ColorInfo` through JSON as the CLI will write it, and render's goldens read and write their manifest (D32). xtask reads cargo's JSON with a small field reader instead |
| thiserror 2.0.21 | core, media, synth, render, playback, audio, agent, camera, cli | Typed library errors without hand-written `Display` impls |
| tracing 0.1.44 | core, media, cli, render, playback, audio, agent | Structured logging, and the target for FFmpeg's log (D12). core logs only what `fs::TempFile` can't clean up (M1 slice 4) |
| tracing-core 0.1.36 | media | The `Subscriber` items (`span::Current`, `callsite::rebuild_interest_cache`) that the thread-local FFmpeg log capture of doctor and probe needs. It was already in the tree through `tracing` |
| tracing-subscriber 0.3.23 (env-filter) | cli | EnvFilter gives `SPHERECUT_LOG` its syntax, and the fmt layer writes to stderr. env-filter brings in `matchers` and `regex-automata` |
| wgpu 30.0.1 (std, parking_lot, vulkan, wgsl) | render | The GPU (D7, D31). Default features off, so only the Vulkan backend and the WGSL front end are built: no GL, Metal, DX12 or WebGPU backend, no SPIR-V or GLSL front end. `std` and `parking_lot` are the two defaults kept: the standard library, and wgpu's locks. A `[[bans.features]]` list in `deny.toml` refuses `web`, `webgpu` and `webgl` (wasm-bindgen, js-sys and web-sys), `angle`, `static-dxc`, `glsl`, `spirv` and `vulkan-portability` if a later crate turns them on; GL, Metal and DX12 aren't banned, since egui_kittest turns them on in test builds (m1-plan section 11). It brings wgpu-core, wgpu-hal, wgpu-types, naga, ash and gpu-allocator among others. With image, bytemuck and pollster, slice 3a adds 57 crates to what a Linux build compiles (`cargo tree --target x86_64-unknown-linux-gnu` on normal and build edges, against ef1a9d1; 56 on normal edges alone), all under the existing licence list; `Cargo.lock` gains 90, the rest for other platforms' backends, which Linux never builds. 3a first said 46, a miscount the first review found |
| winit 0.30.13 (rwh_06, wayland, wayland-dlopen, x11) | app | Not called: named so that eframe's winit gets `wayland-dlopen` back by feature unification, and libwayland is loaded at run time (D36). Never `wayland-csd-adwaita` (RUSTSEC-2026-0192 through ttf-parser), which `[[bans.features]]` refuses |
| naga 30.0.1 (wgsl-in) (dev) | render | The test that each uniform's Rust layout matches its WGSL struct, member by member, which a driver doesn't check (D31). The same naga wgpu builds, so it adds nothing to the tree |
| egui_kittest 0.37.0 (wgpu) (dev) | app | The GUI's tests on lavapipe, through our device with `WgpuTestRenderer::from_render_state` (D36), and its accessibility tree for finding widgets. Not its `eframe` feature, which turns eframe's accesskit on and `[[bans.features]]` refuses. In test builds it turns on wgpu's `gles`, `metal` and `dx12` (D31's row); the shipped binary has none |
| proptest 1.12.0 (dev) | core, sphere, media, render, playback, agent, camera | Property tests, the MP4 fuzzing (D15) and the JSON-RPC reader's (D44) |
| ron 0.12.2 (dev) | core | A serde round-trip test of the time types in a text format |

glam's `serde` feature is on; since M2.1 core depends on glam and sphere for the project model's orientations (D48), which the project file writes through its own `Orientation` form, not glam's.

*Updated in M1 slice 3a,* with the render crate's rows above: cargo-deny
now warns of three more crates in two versions, each inside the new
trees: hashbrown 0.16 (gpu-allocator's) beside 0.17, rustc-hash 1 (naga's)
beside 2, and miniz_oxide 0.8 beside 0.9, both within png. Duplicates
warn rather than fail (D21), and none can be unified from here.

*Updated in M1 slice 5,* with the playback crate: it depends on core,
media and thiserror, and on proptest for its tests, all in the tree
already, so it adds no crate. core's tracing now also logs the first
blocking call on a release build's UI thread (D34). The engine, the
slice's second part, adds render and tracing to playback's
dependencies, and synth and media's `fault-injection` to its tests'.
They are all in the tree already, so it adds no crate either.
The benchmarks, the third part, add sphere and testkit to its tests'
dependencies, and hw-test's perf clips use synth, which xtask had.
Neither adds a crate.

*Updated in M1 slice 6,* with the audio crate (cpal's row above). It
depends on core, cpal, thiserror and tracing, and on testkit for its
Tier 2 test; playback depends on it. It adds 20 crates to what a Linux build
compiles (`cargo tree --target x86_64-unknown-linux-gnu` on normal and
build edges, against 43abcda): `cpal`, `alsa`, `alsa-sys`, `dasp_sample`,
`pulseaudio`, `byteorder`, `enum-primitive-derive`, `mio`, `slab`,
`thiserror` and `thiserror-impl` 1, and nine `futures` crates, all under
the existing licence list. `Cargo.lock` gains 44, the rest for other
platforms' hosts (Android's `ndk` and `jni`, CoreAudio, WASAPI), which
Linux never builds. cargo-deny warns of two more duplicates: thiserror 1
(pulseaudio's) beside 2, and jni-sys 0.3 beside 0.4, both within cpal's
Android tree.

*Updated in M1 slice 7,* with the app crate (the eframe, egui,
egui-wgpu, egui_tiles, winit and egui_kittest rows above). It adds 90
crates to what a Linux build compiles (`cargo tree --target
x86_64-unknown-linux-gnu` on normal and build edges, against 303e364:
142 to 232; the same 90 on normal edges alone), close to the plan's
estimate of about 220 on normal edges (217), all under the existing
licence list but the fonts' (D36). `Cargo.lock` gains 177, the rest for
other platforms' windowing and clipboards. `deny.toml`'s graph is now
Linux's alone (D36), so the duplicates it warns of are Linux's: the GUI
adds calloop 0.13 beside 0.14, calloop-wayland-source 0.3 beside 0.4 and
smithay-client-toolkit 0.19 beside 0.20 (winit's and smithay-clipboard's
Wayland stacks), rustix 0.38 beside 1 and linux-raw-sys 0.4 beside
0.12, nom 7 beside 8, foldhash 0.1 beside 0.2, and a third hashbrown
(0.15); jni-sys's pair, Android's, no longer counts. The cli depends on
app and playback; app on audio, core, media, playback, render, sphere,
glam, serde, thiserror, tracing and wgpu, and on synth and media's
`fault-injection` for its tests.

*Updated in M1 slice 5b,* with ash's row above, which adds no crate: it
was wgpu-hal's already, at the same version.

*Updated 2026-11-01 in M3.2,* with the camera crate (D61): it depends
on core and thiserror, and on proptest, synth and testkit for its tests,
all in the tree already, so it adds no crate. Sphere joins its
dependencies in M3.5, and media depends on it from M3.2's unit (c).

*Updated 2026-11-11 (review-fix slice):* one more duplicate a Linux
build compiles: syn 2.0.119 beside 3.0.9. `cargo tree --offline -e
normal,build --target x86_64-unknown-linux-gnu -i syn@3.0.9` gives
bindgen (ffmpeg-sys-next's build), bytemuck_derive, clap_derive,
futures-macro, serde_derive and thiserror-impl 2; `-i syn@2.0.119`
gives enum-primitive-derive (pulseaudio's), enumn (accesskit's, under
egui), thiserror-impl 1 (pulseaudio's, calloop 0.13's and
smithay-client-toolkit 0.19's), tracing-attributes (tracing's) and
zerocopy-derive (ahash's and half's). Neither can be unified from here:
each side is a dependency's own pin. It costs compile time only, as the
others above do.

*Updated 2026-11-14 (M3.7, D66):* the stitch adds no crate and changes
no manifest. `fs_project_holds_no_rig_global` reads the projection's
module through the dev-dependency on naga that the uniform test above
already has, and render's tests reach synth's rung 1 and the boundary
crate as M3.4 and M3.5 left them.

*Updated 2026-11-28 (M3.6):* the fit adds no crate. render joins
serde's users: a fit's `FitReport` and the table `Entry` that 8.6's
rules make of it are written as JSON by `rig-fit --json` and read back
by its `--second`, with serde_json, which cli had. cli joins
thiserror's: `rig-fit`'s library half, `cli::fit`, is a library module
with a typed error, `FitCliError`, where the rest of cli reports
through anyhow at the program's edge.

*Updated 2026-12-02 by D73 (M3.16):* camera takes serde (derive) and
serde_json from the workspace table, for the stitch profile's file
(`camera::profile`'s `to_bytes` and `parse`), so their rows above name
camera. No crate is new; `Cargo.lock` gains three lines, camera's two
edges and render's dev-dependency on camera (D28), and the app's edge
to camera moves from its dev-dependencies to its dependencies.

## D23. Agent integration: an MCP server and the JSON CLI

*2026-10-24, before M1's code. Pat asked for agent integration so that
"all the agents" can use Spherecut. PLAN.md track A has the criteria.*

What: `spherecut mcp`, a Model Context Protocol server on stdin/stdout,
plus a JSON contract for the CLI and `spherecut call <tool> '<json>'`, all
on one set of request and response types. Read-only by default, with the
read and write roots enforced by the kernel (`openat2` with
`RESOLVE_BENEATH`). A few general tools (`probe`, `look`, `analyze`,
`check`, `doctor`, then `project`, `edit`, `undo`, `redo`, `render`,
`job`, `compare`); later features add edits and fields, not tools.

Why MCP: every agent checked on 2026-10-24 can start a local stdio MCP
server (Claude Code, Codex, Gemini CLI, Copilot CLI, Cursor, Zed, goose,
opencode), so one server reaches all of them without vendor code. stdio
means no port. The CLI path covers agents that only run commands; they
look at frames through PNG files.

What the research found (each fact with its source in
`docs/research/agents-2026-10.md`), which shapes PLAN's criteria:

- MCP has split. Revision 2026-07-28 drops the `initialize` handshake
  (each request carries its version in `_meta`, servers implement
  `server/discover`), and a client that sends `initialize` fails against
  a server that only speaks 2026-07-28. Codex's stdio client still uses
  the handshake by default, Gemini CLI's SDK (1.23.0) tops out at
  2025-06-18, and Claude Code asks for 2026-07-28 and falls back. So the
  server serves 2025-06-18 and 2025-11-25 through the handshake, which
  every client checked can use, and 2026-07-28 too if the MCP layer
  chosen provides it (rmcp does; our own layer would add it when a
  client needs it). Under the stateless revision, state that spans calls
  must be explicit, hence project tools that name the project file.
- Clients cut long calls off: Codex after 60 s by default, Claude Code at
  a per-server wall-clock limit that progress doesn't extend (and it
  moves a call to the background after 2 min), Gemini CLI after 10 min.
  So `render` returns a job at once.
- Images count against Claude Code's 25,000-token tool output limit, and
  a request with over 20 images rejects any over 2000 px. Claude bills
  ceil(w/28) × ceil(h/28) visual tokens, so twelve 768×432 frames cost
  about four times one 12-tile contact sheet. Codex replaces images with
  a placeholder for models without image input. Hence small JPEG
  defaults, contact sheets, and text results that name every tile.
- MCP roots are deprecated and were never access control, so the roots
  are server options. Sampling is deprecated and nothing here needs it.
- Agent Skills (`SKILL.md`) is a standard that Claude Code, Codex, Gemini
  CLI and Copilot CLI all read, from `~/.claude/skills` and
  `~/.agents/skills`. `AGENTS.md` is for agents working on a repository,
  so it isn't used for this.
- The official conformance suite and MCP Inspector run on npm, which the
  prompt rules out, so Spherecut tests its server with its own client.

Not a plugin API: the prompt puts a plugin API out of scope, and this
stays clear of what makes one: no outside code runs in Spherecut, and
tools take data only. It is a public interface, though, so the schemas
are versioned and their changes listed in `docs/agents.md`.

Network: Spherecut makes no network requests, but what a tool returns
goes to the agent's model provider, which `docs/agents.md` says first.
A3's attach socket is local IPC, not network access; it is opt-in, a path
socket with mode 0600, and peers are checked with `SO_PEERCRED`. Pat
confirms that reading before A3.

*Updates D8 and D21.* The review found that `deny.toml` can't see what
FFmpeg does, since FFmpeg is a system C library: M0's probe follows an
HLS playlist to a file outside its folder, and a playlist with `http://`
entries would make FFmpeg use the network. M1 sets `protocol_whitelist`
to `file`, limits the demuxers, refuses nested opens through `io_open`
and adds a clippy ban on `std::net`'s TCP and UDP types, with Tier 1
tests including an `strace` check for network sockets.

*Updated by D24*, which does that, and gives every decoder a
`max_pixels` limit (`MAX_PIXELS`, one of the limits PLAN.md track A
lists). `spherecut frame`'s strace test comes with `frame`.

*Updated by D27*, the JSON contract of the CLI for probe and doctor. Its
envelope, codes and time shapes are in `spherecut_cli::contract` and
`spherecut_core`, for A1's tools to return.

To decide at A1, with a prototype of each:

- **MCP layer.** rmcp 3.7.0 (the official Rust SDK, Apache-2.0, MSRV
  1.88) serves both sides of the split, and Codex's own client uses it.
  It needs tokio: `default-features = false, features = ["server"]` with
  our own tokio stdin/stdout adds 23 crates, none banned, and `cargo
  deny` passes. Its HTTP server feature would pass `deny.toml` unnoticed,
  so it would come with a `[[bans.features]]` allow list for rmcp, which
  was tested to catch that. It has had 15 releases since 2026-07-28, so
  it would be pinned with `=`. The other choice is our own synchronous
  JSON-RPC layer on `serde_json` and std threads, about 800 to 1,500
  lines plus tests (a reviewer's estimate), with no async runtime, at the
  cost of tracking each MCP revision ourselves.
- **Schemas** from the Rust types with schemars 1.x (MIT; dyn-clone,
  ref-cast, serde and serde_json, plus schemars_derive and
  serde_derive_internals for the derive), or written by hand. Either way
  they are checked into `docs/agents/schemas/` and a test compares them
  with what the server advertises.
- **openat2 and `SO_PEERCRED`**, which std doesn't offer: rustix as a
  normal dependency (safe wrappers; its openat2 to be checked first), or
  `libc` calls in an FFI module with SAFETY comments, since `unsafe` is
  allowed only in FFI and GPU modules.

*Decided by D43*: our own layer, schemas by hand, rustix.

Revisit if: a new MCP revision changes the split, or agents converge on
something other than MCP.

## D24. FFmpeg opens only the file Spherecut opened

*2026-10-24, M1. Updates D8, D15 and D23. The criterion is in PLAN.md
M1.*

What: every file Spherecut demuxes is opened by `ffi::open_input`, which
holds FFmpeg to that one file:

- The path must be a regular file. FFmpeg gets `file:` followed by the
  path's bytes, and its file protocol strips the `file:` and opens the
  rest as it is. So `http://127.0.0.1:1/x.mp4` is the path
  `http:/127.0.0.1:1/x.mp4`, and a file named `concat:x.mp4`,
  `subfile,,start,0,end,0,,:x.mp4` or `file:x.mp4` is read as that file.
  FFmpeg took such names for URLs when no directory came before them:
  M0's probe of `concat:x.mp4` read `x.mp4`.
- The demuxer is identified first, with `av_probe_input_buffer2` (the
  function `avformat_open_input` uses) on an `avio_open2` context
  limited to the file protocol. It must be one of `ffi::DEMUXERS`,
  FFmpeg's `mov,mp4,m4a,3gp,3g2,mj2` and `matroska,webm`, which hold
  every camera format in `docs/formats/` (`.insv`, `.lrv`, `.360`,
  `.OSV`, `.LRF` and `.mp4` are all MP4). Any other is refused before its
  demuxer reads anything, with `MediaError::UnsupportedContainer`, which
  names the container as FFmpeg does: "FFmpeg reads list.m3u8 as Apple
  HTTP Live Streaming (`hls`), and Spherecut opens only MP4/MOV and
  Matroska/WebM files". The file is then opened with that demuxer given
  explicitly, so a file swapped between the two opens is still read only
  by an allowed demuxer.
- The format context gets `protocol_whitelist` `file`, a
  `format_whitelist` of the two demuxers, and `enable_drefs` 0 for MOV.
  0 is FFmpeg's default, set here so that a MOV file's references to
  external data are never followed.
- Its `io_open` is `open_only_the_file`. That passes FFmpeg's own
  `io_open` only the open that gives the context its input: for reading,
  into `s->pb` while that is NULL, of the context's own URL, as
  `avformat_open_input` does in FFmpeg 6.1, 8.1 and 9.0. Every other open
  is refused with EPERM and a `tracing` warning, and a refusal while the
  file is being opened fails the open with the URL FFmpeg asked for
  (`MediaError::Open`). `io_close2`, and FFmpeg 6.1's deprecated
  `io_close`, stay FFmpeg's own: the only AVIOContext is the one
  FFmpeg's `io_open` opened.
- Every decoder gets `max_pixels` = `MAX_PIXELS` = 2^27 (16384 × 8192):
  those `avformat_find_stream_info` opens, through its per-stream options,
  and those Spherecut opens, all through `ffi::open_decoder` (`probe`,
  `VideoDecoder`, doctor's probes). That is twice an 11K equirect
  (11520 × 5760), and far above any camera Spherecut reads (the X5's 8K
  is 7680 × 3840). One picture at the limit takes 192 MiB at 8-bit 4:2:0
  and 1 GiB at 8 bytes per pixel, which ProRes 4444 with alpha (decoded
  as 12-bit 4:4:4:4 in 16-bit samples) and 16-bit RGBA PNG take.
  FFmpeg's default `max_pixels` is `INT_MAX`, but its size check
  (`av_image_check_size2`) already refuses a picture whose rows, at 8
  bytes per pixel plus padding, would come to 2^31 bytes: about 2^28
  pixels (16384 × 16000 passes, 16384 × 16300 does not, checked with
  6.1). So `MAX_PIXELS` halves the largest picture a file can make a
  decoder allocate.
- A stream of larger pictures is named by its size, as Spherecut's limit
  and not damage: `probe` warns "stream #0 (sample entry `avc1`) is
  16384x8208, more than the 2^27 pixels (16384x8192) per picture that
  Spherecut decodes" and exits 0, and `VideoDecoder::open` refuses it
  with `MediaError::PictureTooLarge`, before opening a decoder.
  FFmpeg's own account was misleading: its H.264 decoder fails to open
  with "Invalid argument", which `probe` took for a damaged `avcC`, and
  `avformat_find_stream_info` leaves an MJPEG stream at 0x0, which
  `probe` took for a missing frame size; FFmpeg's "Picture size ...
  exceeds specified max pixel count" was only in its log. So
  `open_input` puts back the size the container gave (MP4's sample
  entry, Matroska's `PixelWidth` and `PixelHeight`) when FFmpeg left an
  over-limit stream at 0x0. The check (`TooLarge::of`) pads the width to
  a multiple of 64 first, because FFmpeg checks the limit when it
  allocates a picture, with its rows padded to its SIMD alignment (64
  pixels with AVX-512): its H.264 and MJPEG decoders refuse 16380 × 8194,
  fewer than 2^27 pixels, as 16384 × 8194, so the warning then says
  "which FFmpeg may pad to 16384x8194". That may refuse a picture within
  63 columns of the limit that a build with less padding, or libdav1d,
  which allocates its own pictures, would decode. 16384 × 8192 itself
  decodes (checked with H.264 on 6.1).
- `clippy.toml` forbids `std::net`'s `TcpStream`, `TcpListener` and
  `UdpSocket`, ffmpeg-next's input opens (`format::open`, `open_with`
  and the `format::input` functions), its decoder opens
  (`Decoder::open`, `open_as`, `video` and the like) and its output
  opens (`format::output`, `output_with`, `output_as`, `output_as_with`),
  which take the path as a URL too, so `-o http://...` would write to the
  network. So new code can't open a socket or bypass `open_input`, the
  limit or `Mp4Writer`'s own file handle by accident. The synth crate's
  tests read files they wrote themselves with ffmpeg-next directly, and
  one remuxes into a file of its own, each under an `#[allow]` that says
  so.

Why: the agent integration review (D23) found that `deny.toml` can't see
what FFmpeg does, since FFmpeg is a system C library. M0's probe followed
an HLS playlist to a segment outside its folder, and a playlist with
`http://` entries would make FFmpeg use the network. Each layer covers
what another can't. Limiting the demuxers is the main one, because not
every nested open goes through `io_open`: the concat demuxer opens its
files through a format context of its own, which gets the whitelists but
FFmpeg's default `io_open`. `io_open` stops what the allowed demuxers, or
a later FFmpeg, would open beside the file, and the protocol whitelist
keeps even FFmpeg's own `io_open` to files. With FFmpeg 6.1, M0's probe
already refused the `http://` segment, because HLS limits its segments to
`file,crypto,data`, and the ffconcat file ("Unsafe file name"); the tests
don't rely on either.

Why `file:` and not our own AVIOContext: FFmpeg's file protocol already
seeks, reports the size, retries `EINTR` and honours the interrupt
callback that `VideoDecoder::open_cancellable` uses. ffmpeg-next's custom
IO can't take an interrupt callback (`StreamIo::set_interrupt` is
private to the crate), so our own read, seek and buffer would be more
unsafe code with no more confinement, since `io_open` refuses nested
opens either way. Why identify first: so that the refusal names the
container before its demuxer runs, and the open can't end up with another
demuxer than the one checked. It costs a second open and a read of the
file's start.

Tier 1 tests:

- `ffi` unit tests: `opened_files_are_confined` reads the whitelists,
  `io_open` and `enable_drefs` back from a real context;
  `other_containers_are_refused_before_their_demuxer_runs`;
  `nested_opens_are_refused_and_named`, which allows `hls` so that
  `io_open` alone has to stop a segment outside the playlist's folder and
  an `http://` one; `file_urls_hold_the_path_as_it_is`;
  `decoders_are_limited_to_max_pixels` (a 512 × 128 frame opens at 65536
  and fails at 65535),
  `the_decoders_that_find_stream_info_opens_are_limited`,
  `a_stream_over_the_limit_keeps_its_size` (H.264 and MJPEG under a limit
  of 1000 pixels) and `too_large_pictures_are_named_by_size` (the bounds,
  the padding and the wording).
- `probe` unit test `a_stream_over_max_pixels_is_a_warning_that_names_the_limit`.
- `crates/media/tests/confinement.rs`: `VideoDecoder::open` and
  `probe::probe` refuse a playlist by name, and a URL is a missing path.
- `crates/cli/tests/confinement.rs`: `spherecut probe` refuses, by name
  and with exit 1, an HLS playlist whose segment is outside its folder,
  one with an `http://` segment, an ffconcat file and a WAV file;
  `http://127.0.0.1:1/x.mp4` is "No such file or directory"; files named
  `concat:x.mp4`, `concat:x.mp4|x.mp4`, `subfile,,start,0,end,0,,:x.mp4`,
  `file:x.mp4`, `a:b.mp4` and `http://127.0.0.1:1/x.mp4` are read as
  themselves, not as the `x.mp4` beside them; and under `strace -f` probe
  of all of them opens no `AF_INET` or `AF_INET6` socket and none of the
  files they list. The trace must show the inputs being opened, so a
  trace that saw nothing fails.
- `crates/cli/tests/doctor.rs`: `doctor_opens_no_network_socket`, the
  same strace check, which must see doctor load lavapipe.
- `crates/cli/tests/probe.rs`: a Matroska file with only subtitles still
  fails as having no video or audio stream, and an LRC file is refused
  by name. `a_picture_over_max_pixels_is_a_warning_that_names_the_limit`
  probes MJPEG files from `spherecut_synth::media::write_mjpeg_declaring`,
  64 × 64 frames whose sample entry and frame headers say 16400 × 8200,
  and 16380 × 8194; decoders stop at the header, so the test stays small.
  The branch's first version called the first damaged ("has no frame
  size").
- `crates/synth/tests/decode_errors.rs`:
  `a_picture_over_max_pixels_is_refused_by_size`, the same file through
  `VideoDecoder::open`.

M0's binary under the same strace opened `inside/../outside/private.ts`
and, for `concat:x.mp4`, `x.mp4`, so these tests fail on M0. They pass
on Ubuntu's 6.1.1 and on D2's 9.0.2 build, where every media, CLI and
synth test passes but the six that need FFmpeg's Vulkan device, which
that build lacks (`crates/cli/tests/doctor.rs`, its strace test
included, and `hw_refusal.rs`). The minimal 8.1 build here has too few
demuxers and encoders to run them; for 8.1, Pat's version, the
`io_open` contract was checked in its source.

strace is a Tier 1 prerequisite: `cargo xtask check` stops before
anything else when `strace -V` fails, printing `sudo dnf install strace`
(Fedora), `sudo pacman -S strace` (Arch) or `sudo apt install strace`
(Ubuntu), and the strace tests fail rather than skip without it.
`cargo xtask hw-test`'s prerequisite check lists it too, with the dnf or
pacman command. The tests trace with `--seccomp-bpf`, so only the traced
calls stop the process.

What the confinement changed elsewhere: `probe` refuses other containers
instead of reporting them with `structure: none` (D15). `none` stays,
for MP4 boxes that can't be read, a Matroska header that can't be read
or a Segment with no size, and a container added later without a
structure check. `hw_refusal`'s AV1 test opened the raw `av1-main.obu`,
which needs the `obu` demuxer. Instead of widening the list for a test,
it opens `fixtures/av1-main.mp4`, the same frame remuxed (command in the
fixtures README); doctor still feeds the raw bitstreams to the decoder
and demuxes nothing. The tests use the `hls`, `concat`, `wav` and `lrc`
demuxers only to show that they are refused. `spherecut frame` doesn't
exist yet; its strace test comes with it.

Widening the list: add FFmpeg's demuxer name to `ffi::DEMUXERS` and the
container to `ffi::CONTAINERS`, with a DECISIONS entry that says which
files the demuxer opens besides its input and whether they go through
`io_open` (concat's don't), what `probe` checks of its structure, and
the tests: a file of it probes and decodes, and goes through the strace
test. The likely first are WAV, FLAC or MP3 music beds in M6.

Limits: there is no `codec_whitelist`; any decoder FFmpeg has for a
stream in these containers may run, each under `MAX_PIXELS`. `max_pixels`
bounds one picture, not how many a decoder keeps (references, frame
threads). `TooLarge` checks the size FFmpeg gives the stream, which is
the container's unless a parser reads it from the bitstream, as H.264's
does. So an MJPEG frame header over the limit in a stream whose sample
entry says less still fails while decoding, with FFmpeg's error. A
nested open refused after the file is open, while packets are read, is
only logged; the read that needed it fails as FFmpeg decides. Symlinks
in the path are followed, as by any program; the kernel-enforced roots
for agents are D23's.

Revisit if: Spherecut needs a container outside MOV/MP4 and Matroska; an
FFmpeg release renames these demuxers (the names hold from 6.1 to 9.0) or
opens a format context's input other than through `s->io_open(s,
&s->pb, ...)`; or a camera records pictures larger than 2^27 pixels.

*Updated 2026-11-11 (review-fix slice):* `spherecut render` and `spherecut
mcp`, which open media too, now run under strace beside probe, doctor
and frame (`crates/cli/tests/confinement.rs`'s
`render_opens_no_network_socket` and `mcp.rs`'s
`mcp_opens_no_network_socket`, which calls probe and look). One check,
`assert_no_network`, fails on an `AF_INET` or `AF_INET6` socket or a
`connect` to anything but a Unix socket, and first fails on two planted
lines, its control. clippy also refuses
`std::net::ToSocketAddrs::to_socket_addrs`, the DNS lookup the banned
types don't cover, and `cargo xtask check` runs clippy and cargo-deny
on scratch crates that use a banned type, the lookup and a banned HTTP
crate, each of which must fail (D8). The GUI under strace is still
open: no Tier 1 test runs the window, and gui_smoke runs on odin
without a trace.

## D25. Zero-copy decode-to-render is proved in M1, decided before M3

*2026-10-24, before M1's code. Pat approved it from the stack review
(the "Spherecut stack review" doc of 2026-10-24). Updates D7 and PLAN's
M9.*

The review kept the stack (Rust, FFmpeg through ffmpeg-next with VA-API
as the main hardware path, wgpu on Vulkan, egui), and found that the
copy of each decoded frame to RAM is already the bottleneck: on huginn,
VA-API with the copy decodes synthetic 5760×2880 at 121 fps against 330
fps in software, and X5 8K30 had one run at 1.17× real time. Leaving
zero-copy to M9 "if profiling shows it matters" would leave M3's raw 8K
dual fisheye on that thin margin.

So M1 adds a Tier 2 test that maps VA-API NV12 and P010 frames from an X5
sample to DRM PRIME (`av_hwframe_map`), imports each plane into wgpu as
its own texture (R8 and RG8, or R16 and RG16), renders one frame, and
compares it with the copy path's output, on huginn and odin, plus an 8K30
X5 playback benchmark done both ways. The decision whether zero-copy
becomes the default is made before M3, from those numbers. The copy path
stays as the fallback, and the overlay and doctor say which path is in
use.

Risk: wgpu 30 imports a DMA-BUF only through wgpu-hal, one plane per
texture, and nobody has yet shown RADV importing AMD's tiled and DCC
VA-API planes that way. If per-plane import fails, the fallback design is
to create the Vulkan device ourselves, give it to both FFmpeg (as its
Vulkan hwcontext device) and wgpu, map VA-API frames to Vulkan inside
FFmpeg, and wrap the resulting images for wgpu. So M1's decoder and frame
types must leave room for a frame that lives on the GPU.

Revisit if: wgpu gains multi-planar external memory import, or Vulkan
Video HEVC decode works on both AMD machines.

*Updated 2026-10-24 by odin's first report* (PR #3, `docs/perf.md`): half
of that revisit condition is met. With RPM Fusion's
`mesa-vulkan-drivers-freeworld`, Vulkan Video decodes H.264 and HEVC bit
for bit on odin's discrete RX 7600 and is the only path faster than real
time on every X5 mode (1.61 to 2.23 ×), while VA-API with its copy falls
to 0.81 × at 8K30; huginn's Vulkan failure was Fedora's own Mesa build
lacking the codecs (D38), not the GPU. So the fallback design above is
no longer only a fallback: slice 5b measures zero-copy both ways, VA-API
frames imported as DMA-BUFs and FFmpeg's Vulkan Video decoding on wgpu's
own Vulkan device, and the default path (and its kind, VA-API or Vulkan)
is chosen from those numbers on odin and huginn before M3 (m1-plan
amendment 9).

*Updated 2026-10-30 by slice 5b's path A, as built* (`docs/design/m1-5b.md`).
VA-API frames map to DRM PRIME (`HwOutput::DrmPrime`), each layer one
plane of one object (NV12 as `R8` and `GR88`, P010 as `R16` and
`GR1616`), and `render::dmabuf` imports each layer with wgpu-hal's
`texture_from_dmabuf_fd`. A frame that won't export so (a modifier with
a second memory plane, such as DCC metadata, or a crop on the left or
top) is downloaded instead, and `VideoFrame::transfer` says why.
wgpu-hal doesn't check that the driver can take an image, and an
image it can't is undefined behaviour, so `Importer` asks first,
through ash: the format's modifiers with one memory plane, sampling and
copies, then an image format query with the DMA-BUF handle type for
importability and the largest size. Each frame is imported afresh,
since wgpu tracks a wrapped texture's layout itself and a cached import
would see no barrier when the decoder writes the surface again; the
upload thread keeps the frame until the GPU work that read it is done,
and the frame cache holds at most `SURFACE_CAP` (16) frames on surfaces
a stream, eight under the decoder's extra 24. Ownership isn't moved
from `VK_QUEUE_FAMILY_FOREIGN_EXT`, which wgpu has no hook for; RADV and
ANV read imported DMA-BUFs without it, and the Tier 2 comparison
catches a driver that doesn't. The copy stays the default: zero copy is
`SPHERECUT_ZERO_COPY=1` in the viewer and `frame --zero-copy`, the
overlay counts frames imported, copied and refused, doctor says whether
each Vulkan device can import, and a refused import is copied, said once,
and asked for no more on that player. The Tier 2 tests and
`bench_x5_8k30_zero_copy_vs_copy`, whose rows the choice before M3
takes, run on odin next; odin's sixth run (PR #8) has VA-API's download
at 31 to 122 ms a frame at p50 (5.7K 8-bit to 8K), the cost this
removes. Path B follows on a branch of its own.

*Measured on odin, 2026-10-30* (PR #9, at f3e860d, `docs/perf.md`).
Path A's Tier 2 tests pass: every frame of HEVC Main, Main 10 and an X5
lens came through its import byte for byte, and no import was refused.
Imported, VA-API decodes the X5's 1920² and 2880² modes about twice as
fast as copied (265 and 136 fps a lens unthrottled), level with Vulkan
Video copied, and its 8K modes three times and half again as fast (76
and 59), where Vulkan Video copied makes 63 and 78. The choice before
M3 waits for path B's rows and huginn's.

*Updated 2026-11-11 (review-fix slice):* three claims in path A's note
above are withdrawn (F088, F115). wgpu has a hook for the ownership
transfer after all: a raw barrier recorded through
`CommandEncoder::as_hal_mut`, which path A has submitted ahead of each
upload since M3.8 (`docs/design/m1-5b.md`, "The acquire"), from
`VK_QUEUE_FAMILY_FOREIGN_EXT` on every device Spherecut makes where the
driver lists that family's extension, now that `gpu.rs` opens its
devices with it too (D31); without it the acquire still names
`VK_QUEUE_FAMILY_EXTERNAL`.
"ANV reads imported DMA-BUFs without it" was never run: no Intel GPU has
run path A. And the Tier 2 comparison missed the cause twice:
`zero_copy_matches_copy_path` failed on odin on the same frame (X5 frame
26, view 0) at 0d491ae and at 0663e05 without naming a cause, and the
likely one, RADV's DCC on the slots' 8-bit planes, was found by D67's
pair check, not by it (D77). The comparison now also imports and
renders every other frame before its download, the order the player
takes, and a render that differs says where the frame first parts from
its download: the import's planes, the slot's, or neither, so the
render (F113, F114).

*Updated 2026-10-30 by slice 5b's path B, as built* (`docs/design/m1-5b.md`).
FFmpeg's Vulkan Video decodes on wgpu's own device:
`Gpu::headless_shared` and `for_window_shared` open it through wgpu-hal's
`open_with_callback` with the video extensions, synchronization2, and
two compute queues and a decode queue that wgpu never uses, and
`HwDevice::vulkan_shared` gives FFmpeg the raw handles and those queues
(through `qf[]` from 7.1, the old per-kind fields on 6.1). Wrapping the
decoded image for wgpu is ruled out: it sits in decode layouts wgpu
can't name, and on RADV it is a reference the decoder goes on reading.
So `render::vkshare::Copier` copies it, on a queue of Spherecut's own
and under FFmpeg's frame lock, into a device-local buffer, waiting for
and signalling the frame's timeline semaphore as FFmpeg's own work does;
the upload thread waits for the copy, lets the frame go, stages a wait
on the copy for wgpu's next submit, and fills the slot from the buffer
as the copy path does from its staging. That is one GPU copy of the
picture per frame, and none through the CPU. Zero copy on in the viewer
opens the device shared and takes Vulkan Video's frames this way; a
refusal is copied, said once and asked for no more, as path A's is;
`frame --zero-copy --decoder vulkan` renders one frame through it. On
lavapipe, which has no decode queue, a test-only device with one queue
for all checks FFmpeg's frames into the slots byte for byte; the Tier 2
tests (`shared_vulkan_matches_copy_path`,
`shared_vulkan_frame_matches_the_copy`) and the bench's Vulkan Video
zero-copy rows run on odin next.

*Measured on odin, 2026-10-30* (PR #10, at a13ee07, `docs/perf.md`).
Path B's Tier 2 tests pass, every frame byte for byte through the copy
out of FFmpeg's image, none refused, and path A's again. Path B is the
fastest unthrottled path in every X5 mode (277, 143, 78 and 81 fps a
lens), 3 to 9 % ahead of Vulkan Video copied and of VA-API imported,
with no download and a quarter to two thirds of Vulkan Video copied's
upload CPU time. On odin, then, the order is path B, VA-API imported
and Vulkan Video copied about level, and VA-API copied far behind. The
choice before M3 waits for huginn, whose Fedora Mesa has no Vulkan
Video H.264 or HEVC until it gets RPM Fusion's
`mesa-vulkan-drivers-freeworld` (Pat's call), so that only path A can
lift its VA-API copy there for now.

*Decided for Vulkan Video, 2026-10-30, before M3 (Pat, from a decision
card; M1 slice 9).* Zero copy is the default for Vulkan Video: the
viewer opens its device shared where the GPU lets it, and Vulkan
Video's frames are copied out on the GPU there (path B). VA-API's
import (path A) stays opt-in until huginn's numbers, and the copy path
stays the fallback for whatever can't be kept on the GPU.
`SPHERECUT_ZERO_COPY` now sets a `ZeroCopy`: `0` copies every frame,
`1` imports VA-API's frames too, and anything else, or nothing, is the
default; doctor's report says which (`zero_copy_mode`, beside the old
`zero_copy`, now true unless it is off). What decided it was odin's
window, not the benches: the noisy 5.7K clips and the X5 pair
presented 51 % to 84 % of the UI frames with `write_texture`'s copy,
81 % to 98 % with the staging belt's (D31) and 94 % to 99 % with path
B. The belt and path B were level on the X5 pair; on the 5.7K clips the
belt was at 86 % and 81 %, path B at 96 % and 94 %, the frames'
download and upload being the traffic the belt leaves on the one queue
the window presents from (`docs/perf.md`, odin's seventh run).

*Noted 2026-11-11 (M3.8, D77).* On odin's RX 7600, D67's pair check
found a kept frame's luma wrong in 3.3 % of frames on both paths, and
0.17 % of copied ones, in 4×2 blocks of the slot's R8 plane, and none
under `RADV_DEBUG=nodcc`. RADV's DCC on the slots' 8-bit planes is the
likely mechanism, so those planes can no longer be rendered to, which
keeps DCC off them (D77). Path A's old "19 of 2764800" flake is probably
the same fault.

*Noted 2026-11-13 (the VA-API stall slice, D79).* Path A imports every
frame afresh, and each import's unmap may gate the window. RADV maps
each DMA-BUF it imports into the process's VM and unmaps it when the
import is freed, without `AMDGPU_VM_DELAY_UPDATE` (read, Mesa 26.2.5
`radv_amdgpu_bo.c` 33-80, 368-394, 885-934). Such an unmap can make the
window's next submission wait for the VCN decodes queued at that moment,
as the copy path's staging free did (D79); that this is what still
gates path A is likely, not measured. On odin path A missed refreshes
with or without a drain: 1.86 passes of 40 to 95 ms a second without
one and 1.25 with `picture`, presenting 0.82 to 0.85 at a UI p99 of 57
to 64 ms (`hw-reports/stall-followup-2026-11-12/report.md`, arms B and
Bp). So path A stays opt-in, and a fix (an import cache, or another) is
a slice of its own. `extra_hw_frames` does nothing for a VA-API decoder
on FFmpeg 8.1.3 and 9.0.2, whose decode pool is dynamic and grows as
needed (`initial_pool_size = 0`, read in n8.1.3 and n9.0.2
`libavcodec/vaapi_decode.c:629`; n8.1.3 `libavcodec/decode.c` 1148-1152
adds `extra_hw_frames` only to a fixed pool); n6.1's pool is fixed
(read, `vaapi_decode.c` 604-619). So zero copy's 24 spare surfaces
matter only on 6.1; on 8.1.3 and 9.0.2 the pool has no cap, and nothing
is lost.

*Updated 2026-11-14 (M3.7, D66):* zero copy reaches a still of a
camera's pair. `frame --zero-copy` on an Insta360 pair imports each
lens's VA-API frame by itself and holds both imports until the render is
done; on Vulkan Video (`--zero-copy --decoder vulkan`) both lenses
decode on one FFmpeg device that shares the renderer's, and each is
copied out of FFmpeg's image by itself (path B). Either way
`StillRenderer` draws the pair from each lens's own `PlaneSource`.
`look` stitches a pair on the GPU too, but decodes both lenses by the
copy path, as it decodes any file: it has no zero-copy option.
`a_pair_renders_alike_on_every_upload_path` holds the bytes, the
buffers, the imports and every mixed pair of them to one picture bit for
bit on lavapipe (control: the buffers swapped between the tracks).
`zero_copy_pair_frame_matches_the_copy` and
`shared_vulkan_pair_frame_matches_the_copy` hold an `.insv`'s `frame
--zero-copy` to a software decode on odin, strictly, and read each
lens's slot back to label one that holds other bytes than its frame's
against D77's signature; they are pending odin. The player's locked
pairs kept their zero copy from M3.8 (D67, D77). *Updated 2026-11-14
(M3.7's last unit):* both passed on odin's RX 7600 at 1a7a64e (PR #40):
each view 0 LSB from the software decode, the reversed binding 92 LSB
off, no slot mismatch and no GFX11 R8 signature.

Revisit if: path B fails or is refused on a GPU that doctor said could
share its device (the copy path takes over, said once a file); huginn's
numbers favour VA-API imported over the copy there (then path A becomes
the default where Vulkan Video can't decode); or the GUI on odin misses
frames with path B where the belt doesn't.

*Updated 2026-12-04 by D71 (M3.14):* the LRV proxy's halves take these
paths with no exception. Where the device is shared, path B has each
member's Copier copy that member's whole decoded picture (`copy_out`,
`shown_regions` at `Placement::FULL`, unchanged), so an LRV frame costs
two decodes and two whole-picture copies, each serving one half, and
fills the member's slot from its half of its own copy through
`Columns::buffer_planes` and `upload_from_buffer`; elsewhere the
copy path fills each slot from the half's bytes (`upload_placed`'s
copies); and a member with columns is downloaded under VA-API's opt-in
import rather than imported, since the copies can't cut an imported
DMA-BUF. Held on lavapipe by
`a_columns_upload_is_its_cut_outs_byte_for_byte` and
`a_columns_buffer_fills_a_slot_as_its_bytes_do` (render's
`tests/upload.rs`), `shared_vulkan.rs`'s packed case (in
`ffmpegs_vulkan_frames_fill_a_slot_as_their_bytes_do`, on lavapipe's
shared Vulkan device, which fills both halves from one copy, the test's
shortcut, not the player's), each byte for byte, and by playback's
`a_vaapi_member_with_columns_is_downloaded`; no Tier 1 playback test
reaches `copy_out`'s columns branch, `upload_on_device`'s download for
a member with columns or `import`'s guard. On hardware,
`zero_copy_lrv_matches_copy` is pending odin, and any VA-API path A row
pending huginn (corrected 2026-12-04 in M3.14's fix round, L11: this
note said path B copied the LRV's picture once for both halves).

## D26. egui stays, checked against a timeline prototype at the end of M2

*2026-10-24, before M1's code. Pat approved it from the stack review.
Updates D7.*

egui is the stack's weakest part (hand-drawn timeline, weaker text
editing and IME than Qt, `egui_tiles` without floating windows), but it
is the only toolkit where the viewer shares wgpu's device with no
interop code. Every toolkit leaves the NLE timeline to be drawn by hand,
so the question is whether egui stays smooth with a real timeline. At
the end of M2, a prototype with about 500 clips on 6 tracks, drag with
snapping and ripple trim, has to hold display refresh on huginn and odin
with fractional scaling, with UI time per frame in the overlay. If it
doesn't, the problem is written up and Pat decides before any switch.
The prepared alternative is Qt 6 / QML through cxx-qt, sharing a
`VkImage` between wgpu and Qt's RHI as Gyroflow does.

To keep a switch cheap, the render core and the project model hold no
UI types: a switch would replace only `spherecut-app`.

Revisit if: the M2 check fails, or `egui_dock` or egui's text editing
changes enough to matter.

## D27. The CLI JSON contract

*2026-10-24, M1. Updates D6, D18 and D23. The criterion is in PLAN.md
M1; `docs/cli-json.md` is the contract itself, field by field.*

What, for `spherecut probe` and `spherecut doctor` now, and for
`spherecut frame` when it lands (M1 slice 4):

- With `--json`, stdout carries exactly one document per run, on success
  and on failure: one line of compact JSON and a newline. stderr carries
  only the log and the `error:` lines for people. The document is an
  envelope, `{"schema", "ok", "result"?, "error"?, "warnings"}`, and `ok`
  is true exactly when there is no `error`. It is built in
  `spherecut_cli::contract`, the CLI crate's new library half, so that
  A1's `spherecut call` and `spherecut mcp` can reuse it. That is where
  it lives for M1 only: the `spherecut` binary is to host `mcp` and
  `call` on spherecut-agent's types, so spherecut-cli will depend on
  spherecut-agent, and spherecut-agent can't depend back on it for
  `Envelope`, `ErrorBody` or the codes (Cargo refuses the cycle, and the
  library half brings clap, anyhow and tracing-subscriber with it). A1
  moves `contract` into spherecut-agent, or into a small crate below
  both that needs only serde, serde_json, core and media, as the module
  does today, and spherecut-cli re-exports it. The JSON doesn't change. *A1.4 did:* it is `spherecut_agent::contract`, since frame's core
  moved there too (`spherecut_agent::still`, a1-plan amendment 13), and
  `spherecut_cli::contract` re-exports it.
- `schema` is one string that names the document and its version:
  `spherecut.probe/1`, `spherecut.doctor/1`, and `spherecut/1` for a
  usage error that names no subcommand.
- An error is `{"code", "message", "path"?, "ffmpeg_log"?}`. A code is
  snake_case and stable; the message is for people. The codes come from
  three places: `MediaError::code()` (every variant has one, listed in
  `MediaError::CODES`), probe's (`probe::codes`) and the CLI's
  (`contract::codes`: `usage`, `files_failed`, `doctor_errors`,
  `internal`). `contract::all_codes()` is their union. A refused nested
  open is now its own variant, `MediaError::NestedOpenRefused`, with the
  same message as before, so that it has its own code.
- probe's `result` is always `{"files": [...]}`, for one file as for
  many, each `{"path", "ok", "report"?, "error"?}`. A damaged file that
  FFmpeg can open has both its report and its error. A failed file has
  its own code (`not_found`, `io_error`, `not_a_file`, `not_media`,
  `unsupported_container`, `nested_open_refused`, `truncated`, `damaged`,
  `no_video_or_audio`, or `open_failed` when FFmpeg can't open it for a
  reason probe can't name), and the run fails with `files_failed`, whose
  message names the first. The report's `damage` and `warnings` are
  problems, `{"code", "message"}`, where they were strings: `truncated`
  or `damaged`; `too_large`, `no_decoder`, `cannot_decode`,
  `unexpected_first_box` or `track_without_stream`.
- doctor's `result` is its report, unchanged, whether or not it found
  errors. An issue of severity error fails the run with `doctor_errors`.
- A `Rational` is the string `"n/d"`, reduced, or `"n"` for an integer. A
  `Time` is `{"exact": "<rational>", "seconds": <float>}`, where `exact`
  is the time and `seconds` is for display. The new `core::FrameTime`
  is a frame's time in clip time (0 at the stream's first presented
  frame, M1 plan section 3.3) and adds `frame`, the frame's index from
  that frame, only when it is known: a constant-rate stream, or a frame
  reached by counting, as the plan's `frame --json` result has it. A
  reader must allow it to be absent. All three read back from these
  forms, ignoring `seconds`, and a `FrameTime` reads `"frame": null` as
  absent, as serde reads any other `Option`. probe's container
  `duration` and `start_time` and its streams' `duration` are `Time`s,
  where they were `[num, den]` arrays of exact seconds; time bases and
  frame rates stay rationals, and `start_pts` stays an integer in ticks.
  probe's times are on the container's timeline, where `start_time` may
  be far from 0, not in clip time; `docs/cli-json.md` says which is
  which.
- A panic under `--json`, on any thread, is still the run's one
  document: a panic hook writes an `internal` error that says where it
  panicked, with no `result` (as for a usage error), and the run exits
  1. Only a signal leaves stdout empty: a crash, such as a fault inside
  FFmpeg, or a kill such as Ctrl+C, which probe and doctor don't catch.
  `docs/cli-json.md` tells readers to treat it as a failure, and to
  report a crash.
- Exit statuses, in `contract::Exit`: 0 the run did what was asked; 1 an
  input or a check failed, doctor's errors included; 2 a command line
  that doesn't parse, as a document with clap's message under `--json`
  and as clap's text otherwise; 3 a codec or device the command itself
  needs is missing, and 4 interrupted, both reserved for `frame` and the
  GUI. probe and doctor never exit 3: a missing decoder is a warning in
  probe, as in M0, and a finding in doctor (D18). `spherecut probe` with
  no file is now a usage error, exit 2.
- The versioning rule: within a schema version, fields are only added,
  never removed, renamed or given another type, and a code keeps its
  name and meaning. New codes, and new values of fields that list
  choices (a stream's `kind`, a camera's `layout`), may appear, so a
  reader ignores fields it doesn't know and handles an unknown code by
  the exit status. Any other change is a new version, such as
  `spherecut.probe/2`.

`crates/cli/tests/contract.rs` holds the codes as a literal list, so a
rename fails a test, and checks that `docs/cli-json.md` has a row for
each code and each exit status. A test in media matches every
`MediaError` variant without a wildcard, so a new variant needs a code.

Why: agents and scripts (D23, A1) need one document to parse, with
stable codes on failure as much as on success. M0 printed one object for
one file and an array for several, gave an unopenable file a different
shape, and printed nothing on stdout for a usage error. One shape for
one file or many saves every caller a special case. Times are exact
because a frame's identity has to survive JSON: 1001/30000 s has no
exact float, so a reader of float seconds has to know the rate and
round to find the frame. A rational as text, not a `[n, d]` pair, reads
the same in JSON, ron, the text output and FFmpeg's own notation, and
can't be mistaken for two numbers. Codes on probe's problems let a script
tell a cut-off copy, worth copying again, from a damaged file without
reading English.

Considered: a `schema` name with a separate integer `version`, as the M1
plan had it; one string is one comparison, and a reader can't check one
half and forget the other. JSON lines, one document per file: a run
would then not be one parse, and a usage error would have no place.
Error codes on doctor's issues: their `what` names the codec or device,
and nothing yet needs to branch on them; they can be added as a field.

Cost: `seconds` repeats `exact`, and a reader that compares floats can
still go wrong, which `docs/cli-json.md` warns about. The envelope's
`warnings` is always empty for probe and doctor in version 1, since
their findings belong to their results; it is there for `frame` and A1.
`mp4.warnings` (strings, each also a `damage` problem with a code) keeps
M0's shape. `mp4.top_level` keeps its `[type, size]` pairs but lists
only the first 64 boxes, with `top_level_omitted` counting the rest,
since a fragmented recording has thousands; the text output still
lists them all. A spherical `stereo` is always a name, `unknown` for a
value the specification doesn't define, with the `st3d` byte in
`stereo_value`, where M0 wrote an unknown one as `{"unknown": n}`: one
type per field is what typed readers and A1's schemas need. A video
stream's `color` and `field_order` are FFmpeg's names, and what a file
doesn't say is FFmpeg's `unknown` (`unspecified` for a chroma location),
as in the text output, not null; null is left for a value this FFmpeg
has no name for. Mapping `unknown` to null later would change a field's
values, which is a new version, so it is settled now.

*Updated in M1 slice 4*, for `spherecut frame`, which joins the
contract as `spherecut.frame/1` (`docs/cli-json.md` has every field):

- **The result** is `contract::FrameResult`, there only when the PNG was
  written: a failed run has no `result`, and keeps the warnings it gave
  before it failed. It has `output`; `frame` (`pts` in the stream's
  ticks, and `time`, a `FrameTime` in clip time); `requested`, a
  `FrameTime` too, with `frame` when a frame number was asked for;
  `exactness`; `size`; `depth`; `view` (the angles and projections as
  given); `filter` (the one rendered with); `renderer` (`gpu` or
  `reference`); `decode` (`path`, and `fallback` with `from`, `code` and
  `reason` when a hardware decode went on in software); `gpu` (wgpu's
  `name`, `driver`, `driver_info` and `device_type`, null for
  `--reference`); `color` (the resolved `ColorInfo`, with the file's
  codes and the `assumed` flags, D30); and `source` (`stream`, `codec`,
  `size`, `pix_fmt`). `depth`, `renderer`, `source.stream` and
  `requested.frame` are beyond the plan's list, which said
  `requested` is `{exact, seconds}`: a run asked for frame 17 says so
  in the shape every other frame time has.
- **`exactness` is `exact`**, its only value in version 1: a seek that
  comes back otherwise fails the run (past the end, damage before the
  target), or is a bug (`internal`). Amendment 8 kept `truncated` as one
  of its values; frame never writes it, since it writes no frame that
  isn't the one asked for. The field stays for A1's tools, which may
  return a keyframe for a fast scrub.
- **Codes.** `contract::codes` adds `output_exists`, `not_equirect`,
  `out_of_range` and `cancelled`, and `contract::codes::warnings` frame's
  warnings: `stereo_left_eye`, `stereo_unknown`, `crop_applied`,
  `pose_not_applied` and `anisotropy_unavailable`. A Matroska or WebM
  file is `not_equirect` with its own message: Spherecut doesn't read
  Matroska's spherical metadata (Spherical Video V2's `Projection`
  element) yet, so it can't tell, and `--equirect` renders it.
  `RenderError::CODES`
  (`no_gpu`, `adapter_not_found`, `gpu_failed`, `too_large`,
  `invalid_input`, `internal`, `out_of_gpu_memory`) joins
  `all_codes()`. So does `no_display`, the GUI's, with slice 7: the GUI
  prints no document, and exits 3 with the message.
  Damage frame may not reach is a warning with probe's code: the damage
  probe finds (`truncated` or `damaged`) before the seek, and what the
  decoder meets after the frame (its cause's code).
- **Exit statuses**, from the code by `contract::frame_exit`: `usage` 2;
  `no_gpu`, `adapter_not_found`, `no_decoder`, `hw_unavailable`,
  `hw_unsupported` and `hw_failed` 3; `cancelled` 4; anything else 1.
  The `hw_*` codes reach the run's error only when `--decoder vaapi` or
  `--decoder vulkan` named the hardware (D39): `auto` falls back and
  says why in `decode.fallback`. The plan's table had `hw_unavailable`
  and `hw_unsupported` at 3; `hw_failed` is there too, since a device
  that fails mid-decode is the device's failure, not the file's (D30).
  What clap can't check is a `usage` error with exit 2 in frame's
  schema too: a `--fov` past the projection's limit, `--reference` with
  `--filter aniso`, a `--size` past the GPU's texture limit and a
  `--stream` that isn't a video stream.
- **Amendment 8's mapping**: a seek that damage stops short of its
  target (`Exactness::Truncated`) fails with the damage's cause,
  `DamageCause::code()`: a cut is `truncated`, a read error `io_error`,
  a cancelled read `cancelled` and anything else `damaged`, naming the
  last good frame's time. A cut inside the first frame's own data is
  `decode_failed` ("the video stream has no frames"), since there is no
  last good frame; probe's `truncated` comes first as a warning.
  *Slice 4's review* added: `--frame N` on a variable-rate stream,
  which counts frames from the first, fails the same way when damage
  stops the count (it was `decode_failed`, with no time), naming the
  damage event's last good frame. On a constant-rate stream `--frame N`
  is the frame shown at N's time, and frame checks that it is frame N:
  when it is another, frames are missing there (the decoder lost them,
  or the index skips them), and the run fails `damaged` ("has no frame
  N: at its constant rate frame M is shown in its place"), or
  `out_of_range` when M is the last frame. A `--time` or `--frame` so
  far past the end that the stream's time base can't hold it is
  `out_of_range`, with the clip's range, like any other past the end
  (it was `decode_failed`). A Matroska file shorter than its Segment is
  now a cut the decoder sees (D13), so a frame past it is `truncated`
  rather than the last frame rendered as the one asked for.
- **The order of the checks** is the plan's: the output before any work,
  so a missing input with an existing output is `output_exists`; then
  probe and the layout, the GPU, the decoder, the seek. Whatever fails
  first is the error.
- **SIGINT.** `cli::interrupt`, the binary's one `unsafe` module (D28),
  installs a handler with `sigaction(2)` once, in frame only, after the
  output check and before the temporary file is made: `SA_RESETHAND`, so the default action is back as soon as
  it runs and a second Ctrl+C kills the process (130, no document), and
  `SA_RESTART`, so the system calls it interrupts on other threads are
  restarted rather than failing FFmpeg's reads with `EINTR`, which would
  look like damage. The handler stores `true` in an atomic. The work
  runs on a worker thread; the main thread polls the flag every 10 ms,
  and on the first signal calls `StopSource::shutdown()`, which stops a
  seek between frames and raises FFmpeg's interrupt flag inside a read.
  The other steps (probe, the GPU's set-up, the render, the PNG's
  encode) take no stop token: the worker checks between steps, so there
  the first Ctrl+C takes effect when the step ends, seconds later at a
  large `--size`. Whatever error the worker then returns, the run's is
  `cancelled`, with exit 4 and its document, and the temporary file is
  dropped. When frame starts with SIGINT ignored, as a non-interactive
  shell starts a background job (`cmd &`), it installs nothing and the
  signal stays ignored, as Unix has it for such jobs; it asks for the
  current action first (slice 4's review found the handler replacing
  `SIG_IGN`). probe and doctor make no `rt_sigaction` call for SIGINT
  at all, so Ctrl+C ends them at once, as before.
- Without `--json`, frame prints one line on stdout (`wrote out.png:
  1920×1080 rectilinear 100° at 0.4 s (frame 12, pts 12012), decoded in
  software (VA-API: …), rendered on …`), its warnings go to stderr as log
  lines, and an error as `error:` and FFmpeg's lines.

Tested in `crates/cli/tests/contract.rs`: frame's envelope on success,
on a missing file and on a usage error; exits 0 to 3 with one document
each (no Vulkan driver at all through `VK_DRIVER_FILES` and
`VK_ICD_FILENAMES` naming a file that isn't there, and `--decoder vaapi
--render-node /nonexistent`); Ctrl+C
300 ms into a seek on `long-gop`, which must end with exit 4,
`cancelled`, no output and no temporary file, before the seek would
have ended; a frame started with SIGINT ignored, which a SIGINT then
doesn't stop (`/proc`'s `SigIgn` keeps it, `SigCgt` doesn't get it);
and strace's record of who installs a SIGINT handler (frame: a query,
then the handler). `crates/cli/tests/frame.rs` runs every other error row, among
them `adapter_not_found`, `no_decoder` (a sample entry FFmpeg doesn't
know) and `--decoder vulkan` on lavapipe, which is `hw_unavailable`
since the row shows the Vulkan loader lavapipe's ICD alone, so every
Vulkan device FFmpeg lists runs on the CPU, on a machine with a GPU
too (D37).
`hw_unsupported`, `hw_failed` and `anisotropy_unavailable` can't be
reached here: there is no decoding device to refuse a stream or fail,
and lavapipe has anisotropic filtering. It has the feature only: on
Mesa 25.2.8 (LLVM 20.1.2) its `--filter aniso` renders byte for byte
what `iso` does, on views that squeeze the source (rectilinear 160°,
fisheye 360°, rectilinear 90° at pitch 80°), so `"filter": "aniso"`
there changes nothing, and no test in any tier yet tells aniso from
iso (PROGRESS, Next: render's Tier 2 at H1, or the GUI's slice).

Why the worker thread rather than a flag the work polls itself: the
seek can sit inside one FFmpeg read for a long time, and the main
thread has to be free to raise FFmpeg's interrupt flag there. Why
`SA_RESETHAND`: a run that doesn't stop on the first Ctrl+C (a driver
call that doesn't return) must still die on the second, as the user
expects.

Revisit if: a caller needs codes on doctor's issues or one document per
file of a long run; or A1's schemas want another time or error shape, in
which case that is a version 2 of these schemas, never a silent change.

*Updated 2026-11-11 (review-fix slice):* the Codes bullet's Matroska
message is gone (F070, F128). Since A1.6 probe reads a Matroska or WebM
file's `Projection` and `StereoMode` elements from FFmpeg's side data
(D46), so frame has treated a tagged Matroska equirect as an equirect
since then, and only one without a `Projection` element reached that
message, which blamed metadata left unread. Such a file now gets what an
MP4 without `sv3d` gets: `not_equirect`, saying it is 2:1 with no
spherical metadata and may not be an equirect (or what else it is), and
`--equirect` renders it. `crates/cli/tests/frame.rs`'s
`a_matroska_file_is_equirect_when_its_projection_says_so` renders a
tagged remux with no flag and refuses an untagged one.

## D28. Crate layout, rust-version 1.95 and where unsafe may appear

*2026-10-24, M1 slice 3b. The M1 plan's D26 (section 2); updates D1,
whose 1.95 half landed with slice 3a. Updated by D48: core depends on
sphere and glam. Updated by D52: `export` depends on core, sphere, media
and render and forbids unsafe, and the image metrics are render's
`compare`, not testkit's. Updated by D65 (M3.4): render gains `seam`,
the seam's masks, strips and signature, and its CPU reference gains
`render_rig`, a lens pair's stitch.*

What:

- **Crates**, as slice 3 leaves them: `core` (exact time, the frame and
  colour vocabulary, stop tokens), `sphere` (projection maths, the view
  convention, pixel mapping), `media` (FFmpeg: confinement, probe,
  doctor, decode and seek, D24 and D29), `render` (wgpu: planes, upload,
  mips, projection, encode, stills and the CPU reference, D31), `synth`
  (generated media and the backends that stand in for FFmpeg), `testkit`
  (Tier 2 gates, benchmark recording, the image metrics, FNV-64), `cli`
  (the `spherecut` binary) and `xtask`. `playback` (workers, the frame
  cache and GPU slots), `audio` (cpal and the clock) and `app` (eframe)
  arrive in slices 5, 6 and 7, with the dependency directions of plan
  section 2.1. *Since M3.4 (D65)* render also holds `seam` (the masks
  the weighted metrics take, the strips about the seam, a bin's shifts
  and the signature) and `reference::render_rig` (the stitch of a lens
  pair in f64); both depend on core and sphere alone, as the rest of
  render does.
- **Directions.** render depends on core and sphere only: never on
  media, and it holds no UI type (D26). Frames reach it through
  `core::video::VideoPlanes`, which media's decoded frames and synth's
  in-memory ones both implement, so the goldens (D32) render without
  FFmpeg decoding anything. playback will never depend on egui. synth
  depends on media, so tests that need both live in `crates/synth/tests/`
  and media's dev-dependencies stay free of synth; render's tests take
  synth's frames, so their binaries link FFmpeg, though nothing in them
  opens a file with it. sphere needs nothing from core yet, though the
  plan drew that edge.
- **rust-version 1.95** for the whole workspace (D1).
- **unsafe.** `#![forbid(unsafe_code)]` at the root of core, sphere,
  render, synth, testkit, xtask and, from slice 5, playback; audio and
  app get it when they land. media has `#![deny(unsafe_code)]` with `#[allow(unsafe_code)]`
  on `mod ffi` and `mod hwprobe`, the two FFI modules D11 allows and the
  only files with `unsafe` in them. cli's binary has
  `#![deny(unsafe_code)]` with `#[allow(unsafe_code)]` on `mod
  interrupt` alone, which slice 4 added: three blocks that zero a
  `sigaction`, empty its mask and install frame's SIGINT handler, whose
  body only stores to an atomic (D27). Its library half (`contract`)
  has `forbid`. Every block keeps a SAFETY comment, which
  the workspace's `clippy::undocumented_unsafe_blocks = "deny"` enforces.
  render stays `forbid` until slice 5b, whose device module opens the
  Vulkan device through wgpu-hal and imports DMA-BUFs, both `unsafe`
  (D31, plan amendments 2 and 9): render then becomes `deny` at its root
  with that one module allowed, as media is.

Where this differs from the plan:

- Through slice 3a only render, sphere and testkit had `forbid`. Slice 3b
  adds it to core, synth, xtask and cli's library, and `deny` with its
  allowances to media and cli's binary, without changing any code: `unsafe` appears only in
  media's `ffi.rs` and `hwprobe.rs`.
- The plan has M9's DMA-BUF import as the first GPU-side `unsafe`, in an
  FFI module of its own. Amendments 2 and 9 moved Vulkan Video and the
  import into slice 5b, so render's exception comes then, in the one
  module that opens the device.
- sphere has no core dependency (above).

Why: M2's export, `spherecut render` and M5 drive the engine with no
window, and the goldens and M3's stitcher feed render without FFmpeg.
`forbid` makes the rule mechanical: an `allow` further in can't lift
it. `deny` at a root with named allowances keeps every exception in one
visible line. bytemuck's derives compile under `forbid` (D22), so render
needs no `unsafe` of its own before 5b. egui 0.37 needs 1.95.

Revisit if: any crate but media, cli and, from slice 5b, render needs
`unsafe`, which then needs an entry that names the module.

*Updated in M1 slice 5b:* render's root is `#![deny(unsafe_code)]`, with
`#[allow(unsafe_code)]` on `pub mod dmabuf` alone: the DMA-BUF import
(an fd duplicated with `BorrowedFd::borrow_raw`, wgpu-hal's
`texture_from_dmabuf_fd` and `create_texture_from_hal`) and the
driver's answers through ash. Path A needs no device of its own, so
the device module stays `unsafe`-free; path B's device through
`open_with_callback` will be the next exception, named here when it
comes. media's `hwprobe` gains one block, the device extension query
behind doctor's `dmabuf_import`, under its existing allowance.

*Updated in A1.1:* a new crate, `agent` (the MCP server and the tools
`spherecut mcp` and `spherecut call` share, D43, D44), depends on core
and media (render and sphere from A1.4), and cli on it; it has
`#![forbid(unsafe_code)]`, its descriptors coming through rustix (D22).
cli's binary gains a second exception, `#[allow(unsafe_code)] mod
exit`: one block that calls `_exit(2)`, so that `spherecut mcp` can
leave while a worker is stuck inside a driver without running exit
handlers under it (D44).

*Updated by slice 5b's path B:* render's second exception is
`#[allow(unsafe_code)]` on `pub mod vkshare`: the shared device through
wgpu-hal's `open_with_callback` and `create_device_from_hal`, the raw
handles given to FFmpeg, and the copier's own Vulkan objects and
submissions through ash (its queue, command buffers, timeline semaphore
and buffers handed to wgpu with `create_buffer_from_hal`). Its one
test-only entry, `single_queue_gpu`, which lets FFmpeg and the copier
share wgpu's queue on lavapipe, is an `unsafe fn` whose contract says
so. media's FFmpeg side, `ffi::vulkan` (the `AVVulkanDeviceContext` made
from the handles, and the frame lock around the copy), sits under
`ffi`'s allowance.

*Updated by D61 (2026-11-01, M3.2):* a new crate, `camera` (cameras'
raw files read from their bytes), depends on core (and on sphere from
M3.5), and media depends on it, never the reverse; it has
`#![forbid(unsafe_code)]`. M3's lens maths and rig go in sphere and its
blending, instrument and fit in render: there is no `stitch` crate.

*Updated 2026-11-11 (review-fix slice):* the Why above says M2's export
and `spherecut render` drive the engine; as built they don't. The
export (D52) runs its own decode, render and encode threads on
`export`'s own types, and `export` depends on core, media and render,
not on playback; the app's export renders beside the viewer on a
device of its own (D56). What the Why argued for still holds: the
export, `spherecut render` and M5 run with no window.

*Updated 2026-11-12 (M3.5's unit (b)):* camera now depends on sphere,
as D61 said it would from M3.5: `insta360::to_calibration` fills
sphere's `rig::Calibration` from a file's strings, `insta360::known`
holds the built-in geometry table as sphere's `rig::Geometry`, and
`insta360::stitching` gives both, the one entry probe and the stitch
read. media depends on sphere too, from M3.5's types stage, to name
the binding and the geometry's status that probe reports. The types
stage's new crate, `boundary` (Pat's calibration as synth's truths and
synth's lens truth as sphere's types, the project review's F137), is
test support beside synth and testkit: only ever a dev-dependency,
with `#![forbid(unsafe_code)]`, so nothing that ships links it.

*Updated 2026-11-14 (M3.7, D66):* the stitch went where D61 put it:
the shader, `rig::pack` and the pair's draws in render, the rig's maths
in sphere, and a pair's open and render for `frame` and `look` in
agent's `still`. M3.7 adds no crate and no `unsafe`: a pair's imports
and copies go through the FFI modules that one stream's use.

*Updated 2026-11-28 (M3.6's unit (c)):* cli now depends on camera.
`rig-fit`'s library half, `cli::fit` (M3 plan 8.9), takes a file's
calibration and the table's geometry for it through agent's
`pair_stitching`, which is camera's `insta360::stitching`, and reads
three things of camera's own: record 2, the camera's thumbnail, which
the fit's outside check registers against our stitch; record 1's
field 2, the model as the file names it; and the table's `Known`, from
which `--known-row` prints the row the table would hold, its evidence
ending with the note `--note` names, which it needs, so that the table
takes the row as printed (D64's note of 2026-11-29). The fit
itself went where D61 put it, in render (`seam::fit`); cli decodes,
calls it and writes what it found. The `fit` feature gates the
`rig-fit` binary alone, and adds no dependency.

*Updated 2026-12-02 by D73 (M3.16):* core gains `dirs`, the user's
folders by the XDG rule (`home`, `config_home` and `data_home`, over
pure forms that take the environment as a getter), and `fs` gains
`open_regular`, which opens a file only when it is a regular one of at
most a given size, without waiting on what its path names. camera
gains `profile`, the stitch profile store: the one module of camera
that opens files by path, its own in a camera's folder one name below a
root its caller gives, and through `load` a path its caller gives
(its trailer readers take `impl Read + Seek`, D62). The app depends on
camera normally, beside app → media → camera, for the store's jobs
(camera was only its tests' before), so ARCHITECTURE.md's crate map
gives the app camera; render takes camera as a dev-dependency, for its
test that a project renders the same once its profile is deleted. No
crate is new and no `unsafe` comes in.

## D29. MediaBackend and frame-exact seek

*2026-10-24, M1 slice 2a. Updates D13. The M1 plan's D27 (section 3.3,
`docs/design/m1-plan.md`); hardware decoding and fallback join it in
slice 2b.*

What:

- Everything above media opens media through `backend::MediaBackend`
  and decodes through `VideoDecode`. `FfmpegBackend` opens a confined
  (D24) software decoder; synth's `SyntheticBackend` and `GatedBackend`
  stand in for it in tests. Hardware decoding through the trait (slice
  2b) and audio (slice 6) return `MediaError::NotYet`, code
  `not_implemented`, until they land.
- Clip time 0 is the first presented frame: `origin_pts` is its pts,
  and clip time is (pts − `origin_pts`) × `time_base`, whatever an edit
  list or B-frame delay does (ARCHITECTURE.md, "Time").
- `seek(at, Exact)` returns the frame with the greatest pts at or before
  T = `origin_pts` + ⌊at / tb⌋, later frames winning ties. It says how
  that frame relates to `at`: `Exact`; `BeforeFirst` (at < 0, the first
  frame); `AfterLast` (at or past the end of the last frame's interval,
  the last frame); `Truncated { last_good_pts }` (the file is damaged
  before T: the last frame before the damage, with a `Damaged` event; a
  seek to exactly that frame's pts is `Exact`, with the event). A frame
  that comes out after reading has failed, as the decoder drains, may
  follow frames the damage lost (a cut inside B-frame 13 loses 13 and 15
  but not 14 and 16), so a seek whose first frame past T is one is
  damaged too, and the "already showing it" shortcut doesn't trust it.
- The algorithm is seekprobe's, as the plan gives it: a BACKWARD seek to
  T, and when the first frame out is after T (and isn't the first frame
  of the stream), a seek again to just before the keyframe it landed on,
  up to `MAX_ATTEMPTS` (8) times, then from the start. A seek past the
  cut of an MP4 cut short, whose `moov` lists samples the cut took, lands
  where nothing can be read; it seeks again to the last keyframe whose
  data the file holds, by its dts plus the least lag (the MOV demuxer
  shifts a seek's target back by it), and decodes forward to the cut,
  rather than from the start. The landing is the first packet read after
  the seek, by its dts, or its pts when it has none, as Matroska's
  packets mostly don't: the timestamp the demuxer's index and
  `av_seek_frame` compare. A target in the GOP being
  decoded decodes forward with no seek: the keyframe the index names for
  T has been read (for H.264, the last before T that may start an exact
  decode, below). The index lists keyframes by dts, so T is shifted back
  by the least lag of pts behind dts over the keyframes read, as the MOV
  demuxer shifts a seek's target. The index is used only when it lists
  something after the last packet read (a Matroska demuxer's lists only
  the keyframes read until it has read Cues); otherwise, and with no
  index, T within a second decodes forward.
- `seek(at, Keyframe)`, for scrubbing: one BACKWARD seek and the
  keyframe it lands on, whatever its pts, flagged `KeyframeOnly` (its
  leading pictures are dropped, below). It is after T when T is one of
  that keyframe's leading pictures; otherwise an exact seek to T after it
  decodes forward, unless FFmpeg doesn't vouch for an H.264 keyframe
  (below). Past the cut of an MP4 cut short it is the last
  keyframe the file holds, with a `Damaged` event. Step back is an exact
  seek to pts − 1.
- Frame N of a constant-rate stream is at (N + ½) frame durations
  (`seek::frame_address`, `seek_frame`); of a variable one, counted from
  the start. An MP4 track's rate is constant when every sample but the
  last lasts the same in `stts` (in a time base of one over the track's
  timescale) and its `ctts` offsets show the frames as evenly: every
  sample on one slot of the decode-time grid, shifted alike, no two in a
  slot and none left out, as reordered B-frames are (tracks of more than
  2^26 samples count as variable), and its edit list, if it has one,
  shows the media once: one edit that isn't empty, at rate 1. FFmpeg
  drops frames where one edit's piece meets the next, so frame N of a
  spliced track isn't where its rate puts it. FFmpeg sets a Matroska
  track's average and real rates both from its default duration, which
  says nothing of its blocks, so its rate is constant when the two agree
  within a millionth of a standard rate (FFmpeg reads 59.94 as
  19001/317), the first 64 packets' pts, read at open and sorted, lie
  one frame apart on that rate's grid to the millisecond (bar the last
  16, which B-frames may still fill, unless the stream ended), and every
  Cues entry lies on it. The seek back to the start after that read is
  the demuxer's first seek, which is when it reads Cues written after the
  clusters, as FFmpeg writes them.
- The stream ends where its `duration` says (MP4), else Matroska's
  per-track `DURATION` tag, else the file's duration: `info().duration`
  and `AfterLast` both use it. When the container says nothing, or ends
  the stream at or before its last frame (a raw MOV whose last sample has
  no duration), the last frame's pts plus its duration, else the average
  frame duration, takes its place, and `info().duration` says so once
  that frame has been decoded.
- FFmpeg hands out the frames it flags corrupt
  (`AV_CODEC_FLAG_OUTPUT_CORRUPT`), and Spherecut drops them: decoded
  from references a seek skipped, they are not frames of the stream as a
  decode from the start shows it. After a seek away from the start, and
  for H.264 at open and from the start too, it also drops, by pts, the
  frames shown before the keyframe decoding began at that come out
  before it: its leading pictures (open-GOP B-frames, RASL and RADL
  pictures; at the start FFmpeg drops HEVC's RASL pictures itself, and
  its RADL pictures there are frames of the stream). FFmpeg 6.1's
  H.264 decoder flags those it decoded without their references, except
  as it drains at the end of the stream; RADL pictures decode whole,
  but are not the keyframe. A target among them is reached by the seek
  again to before that keyframe.
- `next_frame` returns an error only when the stream can't go on (a
  read failed), and again on every call until a seek; damage it decodes
  past is a `Damaged` event, as in a seek.
- Seeks stop through `core::cancel`'s generation tokens, checked before
  each packet is read and each frame is taken, which leaves the demuxer
  in a known state. The next call goes on just after the frame handed
  out last: it seeks (to just before that frame's pts when the stream has
  tied pts, from the start where every seek goes there) and decodes up to
  it without making it again, finding the frame after it by its place
  from the start where that is known, else by pts and its rank among
  the frames that tie with it. A rank counts from where decoding began,
  so the seek goes before their pts only when decoding had begun before
  the first of them, and else to their pts, landing where it was
  counted from; a frame seen to be the last of its ties needs no rank.
  When that can't tell the frame apart for sure, the frame after it
  starts a run of its own. `next_frame` hands a frame out only once the
  frame after it is known (for its duration), and keeps it for the next
  call when stopped first. FFmpeg's interrupt flag (`VideoRequest::interrupt`)
  is for shutdown only, since it ends the stream for good (D13).
- A seek clears a read failure and the end of the stream, so a seek back
  into the good part of a truncated file decodes again. It does not
  clear a device's refusal. This updates D13, where a read error was
  sticky.
- Of frames that tie, the later is shown, and the decode keeps the
  frame with the greatest pts at or before T, not the last one out.
- Timestamps that go backwards in decode output mark the stream not
  exactly seekable (`DecoderEvent::NotExactlySeekable`), and its timing
  variable, since frame N is then the Nth decoded. Exact seeks then
  decode the whole stream from the start for the frame shown at T and
  again up to it, before any shortcut, and the seek that first sees the
  step does itself again so; they say `AfterLast` and `Truncated` as
  other seeks do. A stream whose frames have no timestamps gets index ×
  frame duration and always decodes from the start.
- A frame carries its `run` and its `seq`, its place in decode output in
  the run, so that frames of one run with consecutive `seq` are adjacent.
  The cache links runs by them. A run starts at each demuxer seek (a seek
  that decodes forward goes on with the run before it, and so does the
  next call after a stopped seek), and at the first frame handed out
  after packets went in while catching up skipped frames, since a frame
  the decoder skips leaves no trace. Every frame decoded takes a `seq`,
  handed out or not, in `FfmpegVideo` and `SyntheticBackend` alike.
- `catch_up(Some(t))` skips non-reference frames (`AVDISCARD_NONREF`)
  until a packet with a pts at or after t is sent, and returns no frame
  before t. Packets go in in decode order ahead of the frames coming out,
  so stopping at the first frame out at or after t would already have
  skipped B-frames just after it. A seek ends it; so does
  `catch_up(None)`, and a later t carries it on. Ended (by a seek, by
  `None` or by an earlier t) after it passed frames over, it leaves the
  decoder to find its place again, so the next frame is the one after
  the last returned and a seek doesn't decode forward over the gap. A
  stream whose frames are counted from the start skips none.

Where this differs from the plan: the landing falls back to pts
(Matroska); `forward_is_cheaper` asks whether the index's keyframe for T,
shifted by the keyframes' lag, is at or before the last packet read (the
plan says the next one to be read, the same GOP test), and uses the
index only when it lists what lies ahead; the end of the stream falls
back to the last frame's interval when the container says nothing or
ends it too early; corrupt frames are output and dropped rather than
left to FFmpeg, and a seek's leading pictures are dropped by pts; a seek
past an MP4 cut starts from the last keyframe the file holds; Matroska's
constant rate is checked on its first 64 blocks and its Cues, not every
block; MP4's needs `ctts` and the edit list as well as `stts`; the trait
method is `decode_path()`, not `path()`, beside the file path; frame
addressing is free functions; and catch-up ends on a packet's pts.

Why: seekprobe measured a naive BACKWARD seek missing 11 of 40 frames on
open-GOP HEVC and 8 of 40 on H.264: the leading pictures after a keyframe
whose dts is at or before T but whose pts is after it are dropped without
a word. The seek oracle (`crates/synth/tests/seek.rs`) checks every clip
of the set against a sequential decode, by pts and by a hash of the
planes, at four times in each frame's interval, in order and shuffled,
and the frames after each; the naive seek misses frames of both open-GOP
clips, and n frame durations misses frames of the Matroska remux. FFmpeg
6.1's H.264 decoder, left to drop corrupt frames itself, also loses the
frames still in its reorder buffer at the end of the stream: after a
seek to the last keyframe of an open-GOP clip its last frame never came
out. The half-frame offset survives Matroska's millisecond timestamps
(at most 0.5 ms off, against half an interval of at least 8 ms at
60 fps). The review of slice 2a found each later rule by a wrong frame
returned as `Exact`: a cut mid-GOP gave frame 12 for 13; a stream whose
pts go backwards gave the last frame out rather than the one shown; a
variable-rate Matroska file with a 30 fps default duration gave 28 of
its 30 frames wrong by index, as did an MP4 whose `ctts` tie two frames;
a seek after a stopped catch-up gave the frame before the target; and
on one thread (as slice 2b's hardware decoders run) catching up called
frames adjacent across a frame the decoder skipped. A seek 9 s into a
300-frame Matroska file decoded 271 frames forward before its Cues were
read. The oracle now runs on tied and backwards clips, in MP4 and
Matroska, and checks each seek's cost (one seek and its re-seeks, at
most two GOPs decoded) and every run link. Its second review found more.
After a seek to keyframe 24 of a 25-frame open-GOP H.264 clip, the
leading B-frame decoded without its references came out unflagged at
the drain and was returned as `Exact` for frame 23, and as
`KeyframeOnly`; a keyframe seek on HEVC with RADL pictures gave a RADL
picture. A seek past the cut of a 3000-frame MP4 cut short decoded 1989
frames from the start (now 9), and a keyframe seek there gave frame 0
without a word. An MP4 spliced from two pieces by its edit list read as
constant-rate. Resuming after a stopped seek gave keyframe 8 again when
it tied with frame 7, and in a backwards stream skipped or repeated a
frame, each linked as adjacent. The oracle now runs on those clips too.

Limits: the timestamp-less path can't be reached through the two
demuxers Spherecut opens and has no test. A not-exactly-seekable stream
decodes twice per exact seek, and is found out only when its timestamps
are seen to go backwards: seeks before then trust them. `forward_is_cheaper`
knows a keyframe's pts only as its dts plus the least lag seen, so a
target among the leading pictures of the next keyframe seeks (and seeks
again) rather than decoding on. A Matroska file whose blocks leave its
default duration's grid after the first 64, between Cues entries, still
reads as constant-rate. The run started after catching up skipped is
conservative (any packet sent while skipping starts one) and no test
reaches it: every path a test can drive has decoded the frame after the
last one before skipping begins. It guards a keyframe seek stopped just
after its frame and a frame out after a decode error. Resuming in a
stream whose timestamps go backwards, after a frame handed out before that
was found out (so without its place from the start), takes the first
frame shown at its pts for it, and the frame after that starts a run.

Revisit if: the cache or the GUI needs something `run` and `seq` don't
give; a decoder outputs frames out of pts order in streams that aren't
broken; or FFmpeg's H.264 drain is fixed and the corrupt frames can be
left to it.

*Updated 2026-10-24, against FFmpeg 8.1.3 (D2).* FFmpeg 7.1 and later's
HEVC decoder queues the frames it outputs (all it has left at the end of
the stream, several at once where a keyframe empties its picture
buffer), and `avcodec_flush_buffers` leaves that queue as it is. On one
thread, as hardware decoders run (D30), a frame from before a seek then
came out after it: a keyframe seek into the last GOP of the open-GOP
HEVC clip, after an exact seek there and the frame after it, gave the
clip's last frame, and an exact seek took such a frame for timestamps
going backwards. Before a seek's flush the decoder now hands out, and
the seek drops, whatever it holds ready (at most 64 frames, which don't
count as decoded): with no packet sent, a decoder gives only what it has
made, or what its frame threads are finishing. The oracle's
`on_one_thread_no_frame_from_before_a_seek_comes_out_after_it` opens
open- and closed-GOP HEVC and open-GOP H.264 on one thread and, for every
frame, seeks it, takes the frame after, seeks the keyframe there and a
frame elsewhere; on 8.1.3 it fails without the fix.

From 7.1 the HEVC decoder no longer returns `AVERROR_INVALIDDATA` for a
picture whose slice header or frame start it can't decode: unless
`AV_EF_EXPLODE` is set, it skips the picture with a warning ("Skipping
invalid undecodable NALU"), where 6.1 returned the error from
`avcodec_send_packet` and Spherecut said it as a `Damaged` event. And
from 8.0 it flags the pictures that refer to one it lost
`AV_FRAME_FLAG_CORRUPT`, up to the next IRAP picture, where 6.1 decoded
them from what it had. For the spliced MP4's second keyframe, whose POC
the decoder still holds, the same frames come out either way, none
flagged, so the splice test expects the event only before 7.1. For a
damaged reference picture they don't: Spherecut dropped every frame
flagged corrupt as one decoded from references a seek skipped, so on
8.1.3 (and 9.0.2) the rest of the GOP was lost without a word, and an
exact seek into it returned an earlier frame as `Exact` with no event.
Now only the frames flagged corrupt before the first good frame since
opening or a seek are dropped silently: their references come before
where decoding began. After it, for HEVC (and every codec but H.264,
below), the first of a run of them is damage,
a `Damaged` event like any other the decode goes on past, and it and
the rest of the run are dropped. A seek into the frames lost stays
`Exact` for the frame the decode from the start shows there, with the
event, as damage on 6.1 is. A `Damaged` event raised while decoding
ahead of the frame handed out now names the last frame decoded as
`last_good_pts`, as the event's doc says, rather than the one handed out
before it. `damage_that_loses_a_reference_picture_is_reported_and_seeks_agree`
breaks the slice header of the picture after a GOP's keyframe in
closed-GOP HEVC, with and without B-frames, and in H.264, on frame
threads and on one, and checks the event, that nothing outside the
frames that refer to it is lost or changed, and every exact and keyframe
seek against the decode from the start; on 8.1.3 it fails without the
fix. FFmpeg 7.1.x (libavcodec 61.19 up to 8.0's 62.11) neither returns
the error nor flags the frames, so there the damage is silent: the test
expects no event from HEVC there.

*Updated 2026-10-24, against FFmpeg 8.1.3 and 7.1.3.* That rule took
H.264's corrupt flag for damage too, and it isn't. The H.264 decoder
flags a frame only by where it has seen decoding recover since it began
(an IDR picture, a recovery point SEI, or an I-frame it takes for a
place to start), never for a reference picture it lacks, which it
conceals or fails `avcodec_send_packet` over. From 7.0, in a stream with
B-frames, the frames decoded after such an I-frame and before it comes
out don't count as recovered, and come out flagged though every
reference they need is there; 6.1 hands them out unflagged. In a stream
whose keyframes after the first are I-frames that aren't IDR, with no
recovery point SEI, every seek to a keyframe but the first then raised
a `Damaged` event on 7.x and later, and lost those frames. Now the flag
after the first good frame is damage for every codec but H.264, whose
flagged frames are handed out (`corrupt_is_damage`); before it the flag
still marks, for every codec, the frames decoded from references a seek
skipped. Of FFmpeg's other decoders, VVC's flags as HEVC's does, and
those for AV1 (FFmpeg's own, libdav1d and libaom), VP8, VP9, MPEG-1, 2
and 4, ProRes and MJPEG flag none. The oracle's
`h264_keyframes_without_recovery_points_seek_exactly` strips the SEI
from open-GOP H.264 with 3 and with 2 B-frames, and from one cut at a
keyframe that isn't IDR; FFmpeg flags neither those keyframes nor their
packets as keys, so there the oracle takes the MP4's sync samples
(`stss`) for keyframes. It fails without the fix on 8.1.3 and 7.1.3. The
oracle now also fails a clip on any `Damaged` event, from a decode from
the start or a seek, except the HEVC splice up to 7.0.

*Updated 2026-10-28.* That rule's clips keep 1 reference frame, as
synth's `veryfast` does, which FFmpeg's heuristic needs. Keeping 3, as
x264's default `medium` does, SEI-less open-GOP H.264 lost almost every
frame after a seek on every FFmpeg from 6.1: the decoder fills the gap
in `frame_num` a seek (or a cut's start) leaves with 3 stand-in
references, more than the heuristic allows, so it starts at no keyframe
but an IDR picture and flags every frame up to the next. Spherecut
dropped them all but those FFmpeg drains, unflagged, at the end of the
stream: a cut at the second keyframe of a 40-frame clip opened on its
second last frame and played 2 of its 32 frames, nearly every keyframe
seek gave the clip's second last frame, and exact seeks were right but
decoded from the start, all without an event. For H.264 a flagged
I-frame decoded from the first packet read since opening or a seek
(the file's first, or the keyframe the index lists and the seek landed
on) is now the first good frame (`starts_here`): its slices refer to
nothing. The frames shown before it stay dropped, by their flag and by
pts. Since FFmpeg's parser flags such a keyframe's packet only by its
recovery point SEI, the landing's pts is now taken whatever the
packet's flags: else the leading B-frames FFmpeg drains unflagged after
a seek to a clip's last keyframe were handed out. The landing also
counts now for the keyframes' least lag, which in such a cut no packet
flagged a keyframe gave: with 1 B-frame, an exact seek after a keyframe
seek that landed before its target sought again.
`h264_keyframes_without_recovery_points_seek_exactly` adds SEI-less
clips keeping 3 references, of 30 frames and of 25 (which end on a
keyframe and its leading pictures), a cut of one, and a cut with 1
B-frame; each fails without its fix on 6.1 and 8.1.3.

*Updated 2026-10-28, after its review.* That rule handed out, as
`Exact`, frames that weren't the decode from the start's. Decoding from
a flagged I-frame is right for a cut that starts there and for a
keyframe seek's frame, but nothing in the file says that the frames
after it don't refer to frames before it, and where they do, they refer
to FFmpeg's grey stand-ins. x264 codes a frame it is made to code as an
I-frame before `min-keyint` (at a flash or a scene cut) with no recovery
point, and keeping 3 references it lets the frames after it refer across
it; some muxers list every I-frame in `stss`. On such clips 28 of the 40
exact seeks to a clip's frames, each on a fresh decoder, gave a frame
unlike the decode from the start, with no event, on 6.1 and 8.1.3, and
17 of a batch of 20 on one decoder did. No margin of frames decoded
before the target would do: the stand-ins pass on through every chain
of references. So an exact seek now ends only on frames decoded where
FFmpeg vouches for the decode (`exact_run`): from the stream's first
packet, or, for H.264, from a packet its parser flags a keyframe (an
IDR picture, a recovery point SEI, or an I-frame of a stream whose SPS
keeps one reference frame) when FFmpeg then says decoding has recovered
by the first good frame: it flags that frame a keyframe, or doesn't flag
it corrupt before the stream drains (it flags nothing as it drains).
The decoder's own heuristic was not to count: it takes an I-frame for a
place to start wherever the stream allows few references, and with 2
the frames after one still referred across it. (It still counted, and
the stream's first packet needs a decoder as opening leaves it, which a
flush isn't: the next update makes both so.) Every other codec's
decoders flag a frame that refers to a picture decoding didn't reach,
so for them any landing counts, as before. Where a seek landed elsewhere, the exact seek seeks
again to before the landing, as for a leading picture, a keyframe at a
time and then from the start (`MAX_ATTEMPTS`), and no exact seek
decodes forward from the frames decoded since: `forward_is_cheaper` and
the "already showing it" shortcut need `exact_run`, and for H.264 the
keyframe the index names for T is the last before it that wasn't read
and seen unflagged. A keyframe seek still gives such an I-frame,
`KeyframeOnly`, and playing on from it, or from the start of a cut
there, hands out every frame decoded from it, as d4bfe81 made them. The
rule was to be exact as far as the file says, and wasn't (next update).
Its cost falls on H.264 whose sync samples FFmpeg doesn't flag: there
an exact seek decodes from the start of the stream, so its cost grows
with the target's place in the stream, not with the GOP. Measured on 6.1 and
8.1.3 alike, by frames decoded and seeks (`SeekCost`, summed over an
exact seek to every frame of a clip, each on a fresh decoder, and over
a batch of 20 random exact seeks on one decoder; the machine's load left
the times meaningless): 40-frame clips with I-frames listed at 10 and
22 went from 336 frames and 33 seeks to 900 and 81 (at most 42 frames
for one seek, from 18), their batch from 168 frames to 304; the 30-frame
SEI-less clips keeping 3 and 1 references from 191 to 524 (13 to 33 at
most), their batch from 136 to 244. H.264 with recovery points or
closed GOPs and HEVC decode the frames they did (open-GOP H.264 191 and
136, closed 150 and 128, noisy 1920x960 H.264 and HEVC 961 and 296). Of
`bench_seek_latency`'s clips, the synthetic one and the X5's are HEVC,
unchanged by construction. The X5's LRV proxies (seven of them in
`spherecut-samples`) are H.264 High, 1664x832, of P-frames keeping 1
reference, with an IDR picture every 30 frames, and their `stss` and
FFmpeg's packet flags name those alone (64 of the 1904 packets of
`LRV_20261022_170245_01_009.lrv`), so their exact seeks decode what
they did: on a 95-frame copy of that one, an exact seek to each frame
on a fresh decoder decoded 1474 frames in all and at most 31 for one,
none wrong, before this rule and after it, and after the next update
too. `h264_i_frames_listed_as_sync_samples_seek_exactly`
writes such clips with 3 B-frames and 1, 3 references and 2, and one
that flashes at the first forced I-frame, checks that FFmpeg's parser
flags no forced frame and that a cut from each decodes otherwise than
the clip, and runs the oracle on copies that list them in `stss`;
without the fix it fails on 6.1 and 8.1.3, on a wrong frame after an
exact seek. The oracle now expects no exact seek to decode forward from
a keyframe FFmpeg doesn't flag, and bounds such a seek's cost by a
decode from the start; `h264_keyframes_without_recovery_points_seek_exactly`
still checks that a keyframe seek gives the sync sample and that an
exact seek in a cut decodes forward from its start.

This entry said the frames shown before such an I-frame stay dropped
by pts, which held only after a seek away from the start. FFmpeg drains
a stream's last frames unflagged, so a Matroska cut at the last keyframe
of open-GOP H.264, which keeps that keyframe's leading B-frames (shown
before it, from pts 0), opened on one of them, decoded without its
references, and so did decoding from the start again after a stopped
seek. For H.264 the pts rule now holds at open and on every seek to the
start too. HEVC keeps it after seeks away from the start only: at the
start FFmpeg drops RASL pictures itself, and RADL pictures are frames
of the stream. The decoder's read position, which `forward_is_cheaper`
compares with the keyframe a seek would land on, is now the greatest
timestamp read since the landing, not the last: Matroska's pts go back
at B-frames, and in that cut the last packet read was shown before its
keyframe, so an exact seek after a keyframe seek sought again.
`open_gop_h264_seeks_exactly_and_a_naive_seek_does_not` makes the cut
with the SEI and without; each of the three changes fails it without
its fix on 6.1.

*Updated 2026-10-28, after the review of that rule.* Two things it
leaned on didn't hold, and where they failed it returned wrong frames as
`Exact`, with no event.

FFmpeg's heuristic still counted. Its parser flags every packet with a
recovery point SEI a keyframe, whatever count the SEI gives, so muxers
list it. Where such an I-frame says decoding is right only some frames
on (at x264's next keyframe) and the stream keeps 2 references, or 3
with 1 B-frame on frame threads (the SEI doesn't reach every thread's
context), FFmpeg's heuristic takes the I-frame for a place to start and
flags nothing after it. The first good frame was then unflagged, the
landing counted, and the frames up to the recovery point, decoded from
stand-ins, came back `Exact`: of 60 exact seeks on fresh decoders, on
frame threads, the review counted 30 wrong with 1 B-frame and 2
references, 18 with 3 B-frames and 15 with 1 B-frame and 3 references,
alike on 6.1, 7.1.3 and 8.1.3. Now, for H.264, only a first
good frame that FFmpeg flags a keyframe starts an exact run after a
seek: an IDR picture, or a picture whose recovery point counts no
frames, where the file says nothing before it is needed. The parser's
one-reference case goes too: FFmpeg flags no such frame a keyframe, and
nothing Spherecut reads tells its packet from that of an I-frame whose
SEI counts frames. A landing that doesn't start an exact run is noted,
and the keyframe the index names for T passes over it as over a packet
seen unflagged. `h264_recovery_points_that_count_frames_seek_exactly`
gives the I-frames forced at 10 and 22 a recovery point counting 4
frames, with 1 and 3 B-frames, 2 and 3 references and a flash, lists
them, and runs the oracle in MP4 and Matroska; it fails without the fix
on 6.1 and 8.1.3.

And a flush doesn't leave FFmpeg's H.264 decoder as opening does: its
frame pool keeps the pictures it decoded, where a new pool's buffers are
zeroed (`av_buffer_allocz`). A stream that starts at an I-frame that
isn't IDR and has no recovery point (a cut there), with no B-frames and
3 references, refers to stand-ins for the frames the cut left out, and
FFmpeg's heuristic fires on the first of them before it would colour
them grey, so they keep what their buffers held: zeros after opening,
and earlier pictures after a flush, which differ with what was decoded
before. So decoding from the start again gave other pictures than
opening did, and every exact seek that went there returned them: the
review counted 34 to 40 of a batch of 40 on one decoder, in MP4 and
Matroska, on 6.1 and 8.1.3, and plain FFmpeg gave 34 of 38 frames unlike
the decode from opening after a flush, on 6.1, 7.1.3 and 8.1.3, and
none after opening the decoder again. Now a decode from the stream's
first packet, once packets have been sent, runs on a decoder opened
afresh as it was at open, unless the first frame decoded since opening
was a keyframe (an IDR picture, or a recovery point counting no
frames), after which nothing from before is needed. The flush still
serves every other seek, and a stream that starts on a keyframe, as
every encoder's does. `a_cut_at_an_i_frame_decodes_from_its_start_as_it_opens`
cuts P-only x264, keeping 3 references, at an I-frame its scene-cut
detection made (synth's clips can now cut away to another scene, with
that detection on), checks that the cut decodes otherwise than the clip
and alike twice, and runs the oracle on it with its I-frames listed, in
MP4 and Matroska; it fails without the fix on 6.1 and 8.1.3.

With both, the rule is exact as far as the file says: what an exact
seek returns comes from a decode that began at the start of the stream,
on a decoder as opening leaves it, or at a picture FFmpeg flags a
keyframe because the file says nothing before it is needed. It costs
more where seeks leaned on the heuristic. Measured on 6.1 with the
review's probe (an exact seek to each frame on a fresh decoder, by
frames decoded summed and most for one seek; frame threads): the
60-frame clips with I-frames whose SEI counts 8 frames went from 30, 18
and 15 wrong to none, and from 478 frames (at most 18) to 766 (27), 573
to 744 and 622 to 766; the P-only cut from 24 wrong to none, at the
same 843 frames; x264's intra refresh with keyint 8 and no B-frames
(below) from 8 of 40 wrong to none and from 297 frames (at most 17) to
931 (44), and with 2 B-frames, which was right, from 399 to 931; and
x264 without B-frames keeping one reference, which was right, remuxed
with `-c copy` so its 4 I-frames that aren't IDR are listed, from 485
frames (at most 25) to 1339 (52), in MP4 and Matroska alike: more than
the 1175 (47) it takes with only its IDR listed, as x264 wrote it, as
each first landing on such an I-frame is decoded, noted and sought
before (the parser's one-reference case, below). An
SEI-less clip and the LRV decode what they did, and so, by
construction, do closed GOPs, open GOPs with recovery points, and HEVC.

Limits (from 8.1.3): on 7.1.x HEVC damage to a slice header or frame
start is silent, as above. Outside H.264, a frame flagged corrupt after
the first good one is taken for damage: a decoder that flagged a frame
of an undamaged stream so would raise a `Damaged` event for it. The
oracle cuts the SEI-less clips with 1 and 3 B-frames, not the one with
2: some of its keyframes are shown 2 frames after their decode time and
others 3, and the least lag puts the latter a frame early, so in a cut
of it, with the SEI or without, an exact seek after a keyframe seek
that landed before its target seeks once more than the oracle allows
(`forward_is_cheaper`'s estimate, above); its frames are right. An
exact seek in H.264 whose sync samples FFmpeg doesn't flag keyframes as
frames decodes from the start of the stream, however far in its target
lies, even where the frames after them refer to nothing before them
(an I-frame of a stream that keeps one reference frame, or a recovery
point that told the truth): nothing Spherecut reads says so. So does
one in H.264 whose random access points are recovery points on P-frames
(x264's intra refresh), each landing decoded to where FFmpeg counts
decoding recovered and then sought before, up to `MAX_ATTEMPTS` times.
There an exact seek returned what FFmpeg took for recovered, which in
x264 clips with keyint 8 was unlike the decode from the start for 17 of
80 exact seeks without B-frames and 4 of 80 with 2, as an earlier
review counted; now none is, at the cost above. The oracle has no
intra-refresh clip, and with 3 B-frames and 3 references a keyframe
seek there gives the first frame FFmpeg took for recovered, not the
sync sample. Stepping back or seeking exactly through a long such file
is slow; keyframe seeks aren't. After a keyframe seek to such a
keyframe, playing on hands out the frames decoded from it, which may
refer to stand-ins where the decode from the start doesn't. On a
device, whose surfaces FFmpeg doesn't zero (nor colour grey: it leaves
stand-ins as they are under hardware acceleration), a stream that
starts at an I-frame that isn't IDR, with no B-frames, need not decode
alike each time it is opened, and nothing here checks it. An H.264
stream whose first IDR picture has frames shown before it (a picture
order count that isn't its least) loses them at open; no encoder here
writes one.
`VideoDecoder::open`, which tests and the Tier 2 checks use, doesn't
ask for corrupt frames, so from 8.0 FFmpeg refuses the HEVC pictures
that refer to a lost one and it loses them without an error (D13).

*Updated 2026-10-28, after the checks of main at 498d6e1.* A review of
the reopen and the landing rule found no wrong frame and three faults,
now fixed; the third's fix also ends two older ways one damage was said
twice.

A stream copied from mid-GOP (`ffmpeg -ss T -c copy`) starts at the
keyframe before T, behind an edit list that hides its frame, and FFmpeg
drops the frames an edit list hides. So the first frame decoded wasn't
that keyframe, FFmpeg flagged it none, and every seek that landed on the
stream's first packet opened the decoder afresh (on a device a new
VA-API context or Vulkan video session), though a flush gives the same
frames: the review measured 20 to 25% more time on those seeks, in
software. Now the first packet's NAL units say whether its picture is
one FFmpeg's decoder flags a keyframe: in H.264 an IDR picture, or a
reference picture with a recovery point SEI that counts no frames; in
HEVC an IRAP picture of the base layer (NAL unit types 16 to 23). That
needs the length-prefixed form an `avcC` or `hvcC` box describes (MP4,
Matroska); in Annex B and other codecs FFmpeg's flag on the first frame
decided before and still does. A first packet the units don't vouch for
leaves the rule as it was, so HEVC that starts at a picture that isn't
IRAP still reopens: the pool's leftovers were measured for H.264 only,
and nothing here shows whether HEVC's decoder needs it, so it is left.
`DecodeStats::reopens` counts reopens.
`a_trimmed_stream_seeks_to_its_start_on_the_decoder_it_has` hides an IDR
picture (H.264 and HEVC, behind an edit list of 3 frames), an I-frame
with a recovery point counting no frames (H.264) and a CRA picture
(HEVC), each from a trim at 2 frames past the second keyframe, runs the
oracle on each, and makes 5 seeks that land on the first packet, with
no reopen; without the fix the first clip reopened 5 times. The cut at
an I-frame that isn't IDR still reopens, once per such seek, which
`a_cut_at_an_i_frame_decodes_from_its_start_as_it_opens` now counts.

A reopen that failed (for want of memory, or on a device of decoders)
dropped the stream's first packet, and the flushed decoder decoded on
from the second: its error read as damage, with a `Damaged` event, and
frames decoded without the start came back. With the failure injected,
an exact seek to frame 2 of a 12-frame clip returned frame 6 as `Exact`
after three `Damaged` events, and on the stand-in for a device, the
fallback tests' seek to frame 5 returned frame 8 as `Exact`, with no
fallback. Now nothing more is decoded. On a device the failure is the
device's (`HwFailed`, D30), and the fallback goes on in software; in
software it is an error that this and every later call returns until a
seek, never damage and never a failed read.
`a_reopen_that_fails_is_an_error_until_a_seek_and_never_damage` (a hook
in the decoder, test builds only),
`a_reopen_that_fails_on_a_device_is_the_devices_failure` and
`a_decoder_the_device_cannot_open_again_goes_on_in_software`
(`Fault::Reopen`) fail without the fix.

Decoding can meet one damaged packet more than once between two seeks,
and it was said each time. From an earlier landing after the landing rule
turned one down: each exact seek to frames 13, 15, 20 and 25 of
`h264_i_frames_listed_as_sync_samples_seek_exactly`'s clips, damaged in
the packet after the first listed I-frame, gave two `Damaged` events,
where a decode from the start gives one, on frame threads and on one.
At the cut of a file cut short of its index, after a keyframe seek past
the cut had said it and play went on to it. And on the way back to the
last frame handed out after a stopped seek, which said playback's
damage again with the next frame. `spherecut frame` warns once per
event. Now damage is said once from one seek that hands out a frame to
the next, however often decoding meets it. Each event's damage is told
by what two decodes of the same packets share: a decoder error by the
last packet sent before it (byte position and decode timestamp) and how
many errors came out since that packet was sent, since FFmpeg hands out
packet p's result as packet p + n - 1 is sent on n frame threads, and as
p is sent on one, wherever decoding began; a run of frames FFmpeg flags
as referring to a lost picture by its first frame's pts; and the failure
reading stopped with by its cause, as it ends the stream until a seek.
A seek that stops or fails goes on with what was said before it and
what it said. A fallback carries what was said to software, and the
seek it does again doesn't say what the device's attempt said (D30).
Dropping a turned-down landing's events instead would have fixed only
the first case; the event said is the first meeting's, whose
`last_good_pts` is `None` where it is the landing's.
`damage_is_said_once_from_one_seek_to_the_next` covers the three, and a
stand-in for a device failing before and after the damage while playing
and in an exact seek; each part fails without the fix, and a seek after
says the damage again. Damage on a packet with neither a byte position
nor a timestamp, and a lost picture's run without a pts, can't be told
apart and are said each time.

Also found, and left: in a closed-GOP clip of 27 frames (keyframes every
8 frames, 3 B-frames) behind an edit list of 3 frames, in H.264 and in
HEVC, an
exact seek to a keyframe right after a keyframe seek there seeks again
(1 seek, 10 frames decoded) where the oracle's cost check expects it to
decode on, so the oracle fails such a clip at frame 13. Its frames are
right, and it is so with these fixes and without them.

*Updated 2026-10-28, after the review of `m1/seek-nits`.* The review
found one more fault, older than these fixes, and it is left. FFmpeg's
H.264 decoder can hand out a picture it never decoded. Where a damaged
slice header still parses as far as the start of its picture, FFmpeg
starts the picture, fails the slice and hands the picture out with
whatever its buffer held, with no flag, no `decode_error_flags` and no
error from `avcodec_send_packet`; only its log says "decode_slice_header
error". The frames that refer to it, up to the next IDR picture, are
decoded from those contents, which depend on what the decoder decoded
before. So a decode from the IDR picture before the damage differs
there from the decode from the start, and an exact seek returns its own
decode's frames as `Exact`. Measured on the review's clip, 40 frames of
x264 without B-frames keeping 3 references, with IDR pictures at 0, 10
and 22, with the first 6 bytes of packet 12's slice header zeroed
(`break_slice_header`): in `ffmpeg -threads 1`'s decode, frame 12 is
frame 8's picture byte for byte, and plain FFmpeg decoding from IDR
picture 10 on the same decoder after a flush gives other frames 12 to
21, on one thread and on frame threads, on 6.1, 7.1.3, 8.1.3 and 9.0.2,
while the decode from the start flags no frame and fails no packet.
Spherecut's exact seek to frame 13 returns a frame unlike the decode
from the start's, and so do the 8 frames after it, as `Exact` and with
no `Damaged` event, on one thread and on frame threads, on a decoder
just opened and after playing 30 frames (6.1). With packet 11 broken
too, which fails before its picture starts, `avcodec_send_packet` fails
on it and the seek says the damage once, but its frames are as wrong:
on one thread, and on frame threads after playing 30 frames (the
review's case). The review's case is the same at 92db604, before these
fixes; HEVC wasn't tried.
`damage_that_loses_a_reference_picture_is_reported_and_seeks_agree`
holds because its broken slice header fails before FFmpeg starts the
picture. Matching the decode from the start would take a decode from
the start of the stream, on a decoder as it was then, for every exact
seek past such damage, and on a device not even that, as its surfaces
aren't zeroed. Saying the damage would take FFmpeg's log, read per
decoder. And what such a seek should return is open: the plan's rule
for damage before T (the last good frame, `Truncated`) and D27's
(damage before the target fails `spherecut frame`), against this
entry's (a seek into frames FFmpeg decoded past damage is `Exact`, and
`spherecut frame` warns, in words that put the damage after the
frame). Decided 2026-10-28: the entry's rule is for damage FFmpeg
says; damage that only its log says is damage all the same, and once
read from the log it follows the plan's rule and D27's (`Truncated`
before T, and `spherecut frame` fails). Reading FFmpeg's log per
decoder (its callback names the codec context) comes after slice 5;
until then this is a limit.

## D30. Pixel formats and colour defaults

*2026-10-24, M1 slice 2a. The M1 plan's D28, sections 3.4 and 3.5;
extended in slice 2b with hardware decoding, below.*

What:

- A pixel format is uploaded as it is when `AVPixFmtDescriptor`, read as
  ints (D11), says it is planar or semi-planar (U before V),
  little-endian, 8 to 16 bits with every colour component at one depth,
  in the low bits or, at 16-bit samples, the high ones (P010, P210):
  YUV, planar RGB in FFmpeg's G, B, R order, or gray (`ffi::pixel_layout`).
  Alpha is left out. That is the plan's list (`nv12`, `nv16`, `p010le`,
  `p210le`, `p016le`, `yuv{420,422,444}p` and `yuvj*` at 8 to 16 bits,
  `gray`, `gray10le`, `gray12le`, `gbrp` to `gbrp12le`) and every other
  format of the same shape (`yuv440p`, 9-bit, `nv24`, `yuv411p`).
  `PixelLayout::msb_aligned` is false at 16 bits, where high and low are
  the same.
- Every other format goes through swscale on the decode worker, to the
  native format of the same kind at 8, 10, 12 or 16 bits, whichever holds
  its depth (`ffi::conversion_target`): `gbrp*` for RGB, palette, Bayer
  and XYZ, `gray*` for gray, and `yuv420p*`, `yuv422p*` or `yuv444p*`
  for YUV by its subsampling (`yuv444p*` for any other). The range stays
  what it is, the frame keeps its colour tags, and the flags are
  bit-exact with accurate rounding, so a repack (UYVY to `yuv422p`, RGB24
  to `gbrp`) is exact. `DecoderEvent::Converted` says so once. A format
  without a descriptor, or one swscale doesn't take, is
  `MediaError::UnsupportedFormat` (`unsupported_pixel_format`).
- `color::resolve` turns a frame's codes into the colour shown. A field
  left unspecified, or coded in a way Spherecut doesn't render, takes a
  default and sets its `assumed` flag:

  | Field | Default |
  |---|---|
  | range | full for `yuvj` formats and RGB, else limited |
  | matrix | BT.709 at width ≥ 1280 or height > 576, else BT.601; identity for RGB |
  | transfer | SDR |
  | primaries | BT.709 (coded primaries other than BT.709 and BT.2020 are kept as `Other`) |
  | siting | centre for MJPEG, else left; not flagged where chroma isn't subsampled (4:4:4, RGB, gray), since none matters there |

  YCgCo, constant-luminance and ICtCp matrices take the size rule;
  transfers other than SDR's, PQ, HLG and linear are shown as SDR.
- synth writes 4:2:0 chroma as the average of each 2×2 block, so its
  clips are tagged centre-sited (`CLIP_COLOR`, which changes probe's JSON
  for them from `left` to `center`), and 4:2:2 chroma from the left
  column, co-sited, which is what H.264 and HEVC mean by 4:2:2. x264 and
  x265 write a chroma location for 4:2:0 only (FFmpeg 6.1.1's
  `trace_headers`): for 4:2:2 and 4:4:4, FFmpeg's H.264 decoder reports
  left, its default, and its HEVC decoder unspecified, which
  `color::resolve` takes as left and flags as assumed for 4:2:2 alone.

Where this differs from the plan: the plan sent every converted format to
`yuv444p` or `yuv444p16le`; and its native list is a list, where the
rule here covers more.

Why: converting 4:2:2 or 4:4:4 to 4:2:0 on the CPU loses chroma and
costs 10 to 30 ms per 5.7K frame, so what the GPU can sample is uploaded
as it is. Converting to the same kind, depth and subsampling resamples
nothing, keeps chroma siting meaningful, and keeps RGB out of a YUV
matrix; it is also less data than 4:4:4. Untagged files are common, and
the size rule is mpv's and libplacebo's (swscale assumes BT.601, and
libavcodec doesn't guess); the flags let a person or an agent see a
guess.

Limits: only the formats a rawvideo MOV can carry (UYVY, RGB24) are
converted end to end in a test; the rest are checked by format. Formats
of more than 16 bits, float and hardware formats are never uploaded as
they are.

Revisit if: a camera's format falls outside the rule and swscale's
conversion costs too much (M3's raw formats), or the renderer wants a
format kept that this converts.

*Extended 2026-10-24 in slice 2b: hardware decoding through the
backend, the render node, fallback and the pooled download (section
3.5). Updates D3 and D14.*

What:

- `DecodeMode::Hardware { kind, device, fallback }` decodes on VA-API or
  Vulkan Video, on `device` or, when it is `None`, on the backend's own.
  `FfmpegBackend` opens one device per kind, the first time a decoder
  asks for it, and keeps it in a `OnceLock` with the `HwError` that kept
  it from opening, so every decoder of the backend shares the device and
  the answer. Both kinds open on the render node below, the Vulkan one
  through `open_vulkan_device` (D38), and a Vulkan device on the CPU
  counts as none. Where no Vulkan device is listed as the one behind the
  node, even a node `--render-node` names, Vulkan takes the first GPU
  listed, as D38 does, while VA-API fails with `NoDevice`; the log line
  that says a device opened names the node for VA-API and the GPU for
  Vulkan, with why it was taken. Nothing here prefers one kind: slice 5
  picks it from doctor's checks (m1-plan amendment 9).
- The render node (`media::hw`, over a sysfs root that tests fake) is
  that of the PCI device at the bus id wgpu gives its adapter
  (`<sys>/bus/pci/devices/<id>/drm/renderD*`); else the first
  `renderD*` in `<sys>/class/drm` whose device has the adapter's vendor
  and device ids, both, since an AMD iGPU and an AMD card differ only by
  device id; else `/dev/dri/renderD128`. `--render-node` and
  `FfmpegBackend::on_render_node` override it. wgpu arrives in slice 3,
  so until then no adapter is known and the lookup gives the default.
  `RenderNode` says which node and why ("/dev/dri/renderD129, the GPU at
  PCI 0000:03:00.0").
- Hardware decoders are single-threaded and keep `extra_hw_frames`
  surfaces (`VideoRequest::extra_hw_frames`, 2) beyond their own. Frames
  stay on the device until they are handed out: a seek holds its best
  candidate and the frame after it as device frames and downloads only
  the frame it returns, so what it decodes on the way is never copied.
- `ffi::download_into_pool` copies a device frame into a buffer of the
  decoder's `DownloadPool`: an `AVBufferPool` of one buffer per frame,
  holding every plane of the frames context's `sw_format` at the frame's
  size with rows 256 bytes apart (`av_image_get_linesize` rounded up),
  each plane starting on a 256-byte boundary, plus FFmpeg's input
  padding. The buffer goes back to the pool when the last `VideoFrame`
  holding it drops. A new format or size (the `LayoutChanged` case)
  rebuilds the pool, and frames from the old one stay valid. FFmpeg
  crops device frames only on the right and bottom (`decode.c`), so the
  left and top crop is applied after the copy. Both paths crop exactly
  where the stream says (H.264's frame cropping, HEVC's conformance
  window), as `ffmpeg` itself has since 7.1: `open_decoder` sets
  `AV_CODEC_FLAG_UNALIGNED` on every decoder, and the download crops
  with `AV_FRAME_CROP_UNALIGNED`. FFmpeg's default, aligned cropping
  keeps up to 63 of the columns cropped on the left by a rule that
  depends on the pixel format: YUV420P and NV12 keep different ones, and
  P010 fails (`AVERROR_BUG`), so a stream cropped on the left would not
  come out the same on both paths. VA-API and Vulkan both take a
  destination with any strides (Vulkan may import its memory), so one
  path serves both, and `VideoDecoder::next_frame` uses it too; doctor's
  one-frame probes keep `ffi::download_frame`.
- A device that turns a stream down is `HwUnsupported`. Any other error
  decoding or downloading a frame on the device is `HwFailed`
  (`hw_failed`), sticky like a refusal and never the file's damage: a
  hardware decoder's error can't be told apart from damage it met, and
  software, after a fallback, says which it was. *From 2026-10-28 so is
  a decoder the device can't open afresh to decode the stream's start
  again (D29); before, the stream's first packet was lost and the error
  taken for damage.*
- `Fallback::Software` (`fallback.rs`):
  - **At open**, a device that won't open (`DeviceUnavailable`, in
    `MediaError::Hardware`'s words), a refusal (`Refused(HwRefusal)`) or
    a failure on the first frame (`Failed { after_pts: None }`) opens the
    stream in software, which queues `DecoderEvent::FellBack { from,
    reason }` first.
  - **Mid-stream**, `HwFailed` or `HwUnsupported` from `seek` or
    `next_frame` reopens the stream in software, once, and the software
    decoder takes over the hardware one's place: the last frame returned
    and where it is in its run, the run and `seq` counters, the stream
    facts learnt so far, and catch-up's target. `next_frame` then
    repositions as after a stopped seek and returns the frame after the
    last one returned; a seek the device failed in is done again. So the
    frames handed out are software's, with no gap and no repeat, and
    runs link only frames that follow on. The reason is `Failed {
    after_pts, error }`, after the last frame returned. Events come in
    order: the hardware decoder's, `FellBack`, software's, and
    `LayoutChanged` when software's layout or size differs (NV12 to
    `yuv420p`). *From 2026-10-28 software also takes over the damage
    said since the last seek, and a seek done again doesn't say again
    what the device's attempt said (D29).*
  - Every frame after carries `DecodePath::FellBack { from, reason }`,
    `stats()` counts both decoders' frames, and a `tracing::warn!` gives
    D14's reason: "decoding in software instead of with VA-API:
    <reason>".
  - **`Fallback::Fail`** returns the error: `Hardware`, `HwUnsupported`
    or `HwFailed`. Every Tier 2 test uses it.
  - The overlay's decoder line and badge, the GUI notice and `frame`'s
    stderr note and JSON warning come with the overlay, the GUI and
    `frame`. *frame's came in slice 4 as its result's
    `decode.fallback` and its text line, not as a warning (D39).*
- Media's `fault-injection` feature, which only synth's and playback's
  dev-dependencies turn on (so only test builds have it), adds
  `VideoRequest::fault`. Its
  `FaultPlan` fails frame k, by the order the decoder makes frames in, as
  decoding or downloading it on the device fails (`HwFailed`, "fault
  injected: ..."), on a real device or on a software stand-in labelled as
  one, so that Tier 1 runs every fallback path (`crates/synth/tests/
  fallback.rs`, with its `FaultBackend`, and the player's in
  `crates/playback/tests/engine.rs`, D34). The Tier 2 tests check their
  own checks the same way: they pass on a stand-in and fail on a fault.
  *From 2026-10-28 `Fault::Reopen` fails instead every opening of the
  decoder afresh for the stream's start (D29).* *Updated 2026-11-12
  (M3.5):* the feature also adds `FfmpegAudio::open_faulted` with an
  `AudioFault`: frames dropped at open and not after a seek, as FFmpeg
  8.1's and 9.0's Matroska demuxers drop a CodecDelay's priming, so that
  synth's audio tests run that case on every FFmpeg, and, for their
  controls, samples a seek decodes from before the stream's first handed
  out (D35).

Where this differs from the plan:

- `DecodeMode::Hardware`'s `device` is an `Option`, `None` for the
  backend's own device.
- The backend's `OnceLock` holds `Result<Arc<HwDevice>, HwError>`, not a
  `String`; `HwError` is `Clone` and has `NoDevice { node, reason }`.
- `FallbackReason::Failed` has `after_pts: Option<i64>`, the last frame
  returned, where the plan had `at`: software goes on after it, and it is
  `None` when no frame was returned.
- Mid-stream, software takes over the hardware decoder's place rather
  than running `seek_exact` to the pts after the last frame returned. It
  is the same frame, but found without guessing the next pts in a stream
  whose timestamps tie or go backwards, and with the run and catch-up
  state the seek oracle checks carried over.
- A refusal mid-stream (FFmpeg withdrawing the device's format after
  frames came out) is reported as `Failed`, with the refusal's words.
- On lavapipe with FFmpeg 6.1, H.264 and HEVC are refused as `Withdrawn`,
  not `NotOffered`: FFmpeg has Vulkan hwaccels for them, which fail to
  start because lavapipe has no video queue. MPEG-4 Part 2, with no
  Vulkan hwaccel, is `NotOffered`. The Tier 1 test expects whatever
  `VideoDecoder` reports, and checks the MPEG-4 clip is `NotOffered`.
- `FaultBackend` is in the test file, not `fake.rs`: it needs the
  feature, which only synth's dev-dependency turns on.
- The Tier 2 tests' noisy 5.7K clips are 2 s (60 frames), made by the
  tests and cached in Cargo's temp dir, at about 200 Mbps (x265
  `veryfast`, CRF 18) rather than 100. hw-test's 20 s clips came with
  slice 5 (section 12.4; D37's perf clips).
- The pooled download serves Vulkan too, which the plan left open.
- `DecodeStats` has `download_buffers`, the buffers the download pool
  has allocated, which the pool tests check.
- Software frames of a stream cropped on the left are cropped exactly,
  where slice 2a kept FFmpeg's aligned cropping: their planes may start
  off a 32-byte boundary (swscale, converting one, warns once that this
  is slower), and their size is the one the stream's parameters give,
  which probe reports too.

Why: one device per kind keeps the GPU's decode sessions and memory to
what playback needs, and keeping the error means a missing device costs
one try per backend, not one per clip. Downloading only the frame a seek
returns saves a copy per frame decoded on the way, the copy that makes
VA-API slow on odin (amendment 9). A pooled buffer saves the page faults
of a fresh 25 or 50 MB buffer of ours per 5.7K frame (FFmpeg's VA-API
download still makes its own, below), and 256-byte rows let
render's staging belt copy it in one go (`write_texture` copies in one
go only at its own staging pitch, the row rounded up to the device's
`optimalBufferCopyRowPitchAlignment`, which 256-byte rows meet where the
row is a multiple of 256 already or the device asks for 256; slice 3b
found this, D31). Taking over the hardware decoder's
place makes the continuation exact in every kind of stream the seek
oracle covers, and the fault injection checks it at every frame.

Limits:

- The `*_download_pool_reuses_buffers` tests check the pool by what it
  allocates (`DecodeStats::download_buffers`, counted by the pool's own
  allocator): some buffers in the 30 frames of warm-up, none after.
  The decoding thread's minor faults per frame are reported, not
  limited. *Updated 2026-10-24 by odin's run at 67fa1fd (PR #4):* the
  plan's limit of 50 (section 12.2) was a budget for everything that
  thread does, and on odin's RX 7600 VA-API took 116 per 3840x1920 NV12
  frame and 227 per P010 frame, about one per 95 KB copied, with no
  buffer allocated after the warm-up: the driver's faults, about 10 per
  MB, as radeonsi maps each plane through a staging copy to read it. At
  that size the faults can't check the pool either: glibc hands a freed
  block of up to 32 MiB back from its heap, so even a fresh buffer per
  frame faults in nothing (measured with glibc 2.39). The same reuse made
  the tests' check that the fault counter counts see nothing in 8 MiB
  written, after the VA-API test had freed its frames; it writes 64 MiB
  now, which glibc always maps afresh, and a counter that still counts
  nothing leaves the faults out of the report rather than failing the
  pool check.
- FFmpeg's VA-API download (`av_hwframe_transfer_data`, from 6.1 to
  8.1.3) maps the surface for reading without `AV_HWFRAME_MAP_DIRECT`, so
  it creates a VAImage, which Mesa allocates with `malloc`, has the
  driver copy the surface into it, copies that into our buffer, and
  destroys it: a second full copy, and a fresh frame-sized block per
  frame. Above glibc's 32 MiB (5760x2880 P010, 8K NV12) that block is a
  new mapping each frame, about 12 000 faults and 18 ms more per frame in
  a model of it here. The pool tests report a 5760x2880 P010 clip to
  measure it on the GPU. Slice 5 checks mapping the surface directly
  (`AV_HWFRAME_MAP_READ | AV_HWFRAME_MAP_DIRECT`, vaDeriveImage, where
  the driver allows it) or keeping one image per decoder, before its
  playback benchmarks, unless 5b's zero-copy has replaced the download
  by then.
- An `HwFailed` on a damaged packet hides the damage until software
  decodes the packet again. *Until 2026-10-28 a `Damaged` event could
  then be reported twice, when a seek was done again; now damage is said
  once from one seek to the next across the fallback (D29).*
- The fallback reopens the file and decodes from a keyframe, so a
  mid-stream fallback costs one seek.
- *Updated 2026-10-30 by H1 on odin (PR #7, and the timelines of the
  5.7K benchmarks at f87dc2a):* while the frame cache filled, every
  frame downloaded into a buffer the pool had just allocated, and each
  of its 4 KiB pages faulted in on first touch: about 270 000 faults a
  second, 12 000 a 5.7K P010 frame (one a page of its 50 MB), with
  THP set to `madvise` as Fedora sets it. Vulkan Video's 10-bit download
  took 40 to 51 ms (p50 a second) then, against 18 to 21 once the cache
  was full and buffers came back to the pool, and the decoder ran at 20
  to 24 fps for the first 7 s, under real time; 8-bit took 21 ms against
  9 to 11. The pool's buffers are now mappings of their own, 2 MiB
  aligned and advised `MADV_HUGEPAGE`, so a new 50 MB buffer faults in
  25 huge pages. Here (a VM, THP `madvise`) the first copy into a fresh
  5.7K P010 buffer takes 13.9 ms on huge pages against 172.8 ms on 4 KiB
  ones, and 5.0 ms into one reused. The kernel still zeroes each page it
  hands out; where THP is `never` nothing changes. On odin at 1991a98
  the cache sat in 8.1 to 8.6 GiB of huge pages, a new frame's 10-bit
  download took about 14 ms and a reused one's 5 to 6 (18 to 21 before),
  and the cache filled in 2.5 s rather than 7. The process still counts
  12 150 minor faults for each new frame, as before: most likely the
  GPU's import of the buffer walks it a 4 KiB page at a time and counts
  every page it touches, huge or not; Vulkan Video's reused buffers
  count none. With free memory left in single pages, the kernel
  compacted 395 times in the first 4.6 s, and a new frame's download
  took 15 to 18 ms. Once in four runs, a new frame's download took 50
  to 56 ms for 3 s while the cache passed 5 GiB (a reused one's still 5
  to 6), for a reason not known; `/proc/vmstat` wasn't sampled then.

Revisit if: slice 5 needs a device per stream rather than per backend,
slice 5b's zero-copy replaces the download, or new frames' downloads
take 50 ms again while the cache fills (then with `/proc/vmstat`
sampled beside the timeline: a pool that makes its buffers ahead on a
thread of its own, using huge pages only while the kernel has free ones,
is the fix to try).

## D31. The render pipeline

*2026-10-24, M1 slice 3a. The M1 plan's D29 (sections 4.1 to 4.5);
updates D7. Slice 3b adds the goldens (D32) and the Tier 2 tests.*

*Updated by D49 (M2.3):* the projection pass also renders equirect
output and an output frame with the lens dimmed past it, and the linear
target feeds a YUV pass for the encoders and motion blur's mean.

What:

- **The device.** wgpu 30.0.1 on Vulkan only (`Gpu::instance_descriptor`).
  `AdapterChoice` is `Auto` (discrete, integrated, virtual, then CPU, so a
  box without a GPU renders on lavapipe), `Cpu`, or a name or PCI bus id;
  `SPHERECUT_ADAPTER` names one for the CLI and GUI, and tests pass
  `Cpu` and assert `DeviceType::Cpu`. The device asks for the adapter's
  timestamp features where it has them, wgpu's default limits with 2D
  textures raised to the adapter's own limit up to 16384, performance
  memory hints, and no texture format features. Every device is made in
  one private function, `gpu::open_device`, and `Gpu::from_parts` wraps
  it. For that to hold in the GUI too, slice 7 opens render's device
  itself and hands it to eframe through egui-wgpu 0.37's
  `WgpuSetup::Existing` (`WgpuSetupExisting { instance, adapter, device,
  queue }`): `Gpu::for_window` is `headless`'s path (the instance from
  `instance_descriptor`, `select_adapter`, `open_device`), run before the
  window. On Vulkan the instance needs no display handle; egui-wgpu
  checks that the window's surface can present from the adapter when it
  makes the surface, and fails the window if not, so no check of ours
  comes before it. The plan's
  `WgpuSetup::CreateNew` (section 7) has egui-wgpu make the device with
  its own `request_device`, which never passes through `open_device`, so
  5b's Vulkan Video device wouldn't reach the viewer; the first review
  found the contradiction. Slice 5b replaces `open_device` alone: it opens the Vulkan device
  itself through wgpu-hal 30's `vulkan::Adapter::open_with_callback`, to
  add the video-decode queues and extensions FFmpeg's Vulkan Video wants
  and the DMA-BUF import extensions, then wraps it with
  `Adapter::create_device_from_hal`, and imports frames with
  `vulkan::Device::texture_from_dmabuf_fd` (amendments 2 and 9). Those
  calls are `unsafe`, so 5b's module is render's first exception to
  `forbid(unsafe_code)`.
- **Errors** are `RenderError`, each with its code in the CLI contract:
  `no_gpu`, `adapter_not_found`, `gpu_failed` (a device refused, a
  validation error, a failed readback, a lost device), `too_large`,
  `invalid_input` (an empty size, a plane that doesn't match its layout,
  a PNG that won't read), `internal` (a frame uploaded into a slot of
  another shape) and `out_of_gpu_memory`.
- **A lost device** is an error, never a panic. `Gpu::from_parts` (which
  `headless` uses too) sets the device's lost callback, which marks the
  `Gpu` lost, and its uncaptured-error handler, which wgpu's default
  makes a panic: after a loss the handler ignores the errors every call
  then raises, and before one it logs an error no scope caught and keeps
  the first for `Gpu::check`. Every entry point that touches the device
  calls `check` first and returns `gpu_failed` (`GpuFrame::new`,
  `Uploader::upload`, `Projector::record`, `LinearTarget::new`,
  `StillRenderer::render` and `render_still`, readback), and
  `Uploader::poll` stops reading timers. 3a's first version installed
  neither, so an upload after a loss panicked in wgpu's handler
  (`Device::destroy` in a Tier 1 test now shows each entry point
  returning `gpu_failed`). `Projector::record` returns a `Result` for it,
  where the plan's returned nothing. Slice 5's engine then sets
  `gpu_error`, sends `GpuFailed` and stops its uploads (D34); the
  viewer (slice 7) says the GPU failed and to restart Spherecut. Making
  the device again and uploading the slots again is left for after M1.
- **Canonical planes**, as plan section 4.2 has them: 8-bit planes are
  written straight into `R8Unorm` or `Rg8Unorm`; 9- to 16-bit planes go
  into an `R16Uint` or `Rg16Uint` scratch, and an ingest pass writes
  `R16Float` or `Rg16Float` holding min(code >> shift, 2^b − 1) / (2^b −
  1) rounded to the nearest half, with a shift of 16 − b for P010 and 0
  for LSB-aligned formats (the clamp keeps stray high bits from reading
  past 1). Every format is one wgpu guarantees without optional
  features.
- **f16 stores are rounded in the shaders.** lavapipe converts a
  fragment's f32 into an f16 attachment by truncating, which Vulkan
  allows: measured at 3a's first review, 510 of the 1024 10-bit codes
  came out of the ingest pass a half below their nearest one (up to half
  a code), 1023 of the 4096 12-bit codes (up to two codes), and 124 of
  256 grey levels in the linear target. Every pass that writes f16
  therefore returns a value that is a half already, the nearest one with
  ties to even, so that the store is exact on any driver: the ingest
  pass works it out from the code in integers (no GPU division or log2
  can move a code near a tie, and 12-bit codes come within an f32 ulp of
  one); the mips of deep planes and the projection round their f32 with
  `round_f16` in `shaders/common.wgsl` (bit arithmetic, a scale by 2^24
  for subnormals, and a signed infinity from 65520 up, where the nearest
  half is infinite). The 8-bit mips and the encode pass round to codes
  themselves: the mip pass works each mean of codes out exactly, in
  integers, and returns its nearest code, ties to even, over 255; the
  encode pass returns its target's nearest code, and into an f16 target
  the nearest half (both below, after odin's third run).
- **Mips**: one area-weighted shader for all four formats, a render pass
  per level (for the 8-bit ones a compute pass and a copy since D77, on
  the same means), reading the level above with `textureLoad` and
  weighting each texel by its overlap in integer arithmetic, so odd sizes
  come out exact. At 8 bits the mean of the codes is an integer division
  too, rounded to the nearest code with ties to even (amended 2026-10-28,
  below). Levels per plane are clamp(1 + ⌊log2(max / 64)⌋, 1, 8).
- **Slots**: `GpuFrame` holds a frame's planes with their mips, its
  `Source` uniform and its bind group, for a `SlotShape` (plane formats
  and sizes; the depth may differ, since the ingest normalises it). Level
  0 of each plane is an ordinary texture that a buffer copy, a texture
  copy or a render pass can fill (a render pass only a deep plane's,
  since D77), so a frame already on the GPU (slice 5b) fills a slot
  without `VideoPlanes`: it writes level 0 of
  `GpuFrame::plane_texture`, records the mips with
  `Uploader::record_mips` and sets the uniform with
  `GpuFrame::set_source`, as an upload does (a Tier 1 test fills a slot
  that way and gets the same levels and projection). Slots are made
  inside an `OutOfMemory` error scope.
- **Upload**: `Uploader::upload` writes the planes, then records ingest
  and mips with GPU timestamps around them where the device has
  `TIMESTAMP_QUERY_INSIDE_ENCODERS` (so `UploadStats::gpu_ms` is the GPU
  time of both, on either path; 3a's first span began after the ingest
  passes and timed only the mips, which a Tier 1 test now catches),
  writes the `Source` uniform and submits once, never waiting. `UploadPath::WriteTexture` (the default)
  passes the frame's rows to `write_texture` at their own stride;
  `UploadPath::StagingBelt` copies them into a reused belt chunk at a
  256-byte pitch and records `copy_buffer_to_texture`.
- **The projection** (`shaders/project.wgsl`): rectilinear, equidistant
  fisheye and stereographic, and a blend of two θ(ρ) curves for a morph.
  The LOD is the shader's own: central differences of the direction
  half a pixel either side, through `uv_gradient`, λ = log2 of the
  longer side of the footprint in texels, clamped to the chain.
  `Filter::Isotropic` samples with `textureSampleLevel` at λ (goldens,
  the CPU check, `spherecut frame`); `Filter::Anisotropic` with
  `textureSampleGrad` and a 16× sampler (the GUI). `DebugMode` replaces
  that with implicit derivatives, level 0, or a heat map of λ. Colour is
  one 3×4 matrix from `ColorInfo`, folding the range and Kr/Kb by H.273,
  applied to samples read as code / (2^b − 1), then clamped, through the
  sRGB EOTF (or not, for linear sources) into an `Rgba16Float` target;
  the encode pass applies the OETF into `Rgba8Unorm`, one texel per
  pixel with no filtering, rounded to 8-bit codes in the shader. A
  16-bit still reads the linear target back and applies the OETF on the
  CPU.
- **Samplers**: U repeats and V clamps; U clamps too for an sv3d crop.
  `Placement` gives the cover, the crop and the eye.
- **Stereo**: of a stereo frame only the shown eye, the left, is
  uploaded (its rows from the frame's top-left corner, at the frame's
  stride), into a slot of that eye's size (`Placement::shown`). U then
  wraps at the eye's own ±180°, V clamps at its own poles, its mips never
  mix in the other eye, and the upload is halved. 3a's first slots held
  the whole frame, with the eye's half picked in the uv transform, and
  clamped at the texture's edges, so the other eye bled in where the left
  eye's edges meet it: measured at the first review, 448 of 4096 pixels
  looking back across a left-right frame's seam, and 2652 looking down at
  a top-bottom frame's nadir in a magnified view, since the pole guard
  picks the coarsest level there. The plan's note that a top-bottom
  source's coarsest level can blend one row across the eyes (section
  4.3) no longer applies.
- **The CPU reference** (`render::reference`) is the projection in f64,
  step for step, storing each mip level and the linear target as the GPU
  stores them (an 8-bit level as the exact mean of the codes to the
  nearest code, `reference::halve_codes`, and the nearest f16, both with
  ties to even, which the shaders round to themselves). The Tier 1 tests
  compare `render_still` with it on lavapipe.

Where this differs from the plan, from the evidence:

- The `Source` uniform's members are ordered by alignment, and it adds
  `chroma_scale` beside `chroma_offset`: chroma uv = luma uv · scale +
  offset, with scale = w / (2^s · w_c) and offset = (2^s − 1)(½ − t) /
  (2^s · w_c) for a siting at t between a block's first and last luma
  samples, and 2^s the layout's own subsampling (`PlaneShape::log2_sub`;
  3a's first version took it from the plane sizes, which gave 3 rather
  than 4 for 4:1:1 at a width of 6). The plan's offset alone (½ / W) is
  Left's at even sizes; the scale keeps sizes that aren't a multiple of
  2^s, whose chroma planes round up, aligned away from the ±180° seam,
  and the general form covers every siting. Its `layout` member is
  `kind`, since `layout` is a reserved word in WGSL.
- The `View` uniform holds each projection's constant (`k`: tan(half)
  for rectilinear, half for fisheye, tan(half / 2) for stereographic,
  with half capped as `Lens::half` caps it) rather than the half angle,
  so the shader takes no tangent per pixel.
- Latitude is `atan2(y, |xz|)` rather than `asin(y)`, which keeps its
  precision at the poles in f32; the reference does the same.
- `uv_gradient` has a pole guard the plan's formula lacked: where the
  step is longer than twice the distance from the axis, the ring is
  crossed, so du is ±½ and the radius is regularised, rather than du
  being 0 exactly at a pole and the LOD collapsing there.
- The `Place` uniform of the encode pass has the target's extent, and
  outside it the pass writes black: a `textureLoad` past the texture is
  otherwise implementation-defined.
- The scratch is one texture per plane index, not one per uploader, since
  all of a frame's planes are written before its passes run.
- The StagingBelt is an `UploadPath` of the `Uploader`, not a test-side
  path, so that `bench_upload_5k7` measures the path the trigger would
  switch to, and switching changes nothing else.
- `DebugMode::LodHeatmap` writes luma's λ before clamping in blue, which
  the clamped values in red and green hide.
- The reference returns `Result`: it reads a `VideoPlanes`, and refuses
  a layout the renderer can't sample, as `render_still` does. It also
  has `lod_map` (the heat map) and `render` with a `Placement`.
- Readback copies in bands of at most 64 MiB of padded rows through one
  reused buffer (`readback::BAND_BYTES`). 3a's first readback used one
  buffer for the whole picture, which passes wgpu's default
  `max_buffer_size` of 256 MiB at sizes the device's textures take (a
  16-bit still of 4097×8192, an 8-bit one of 8193×8192) and failed there
  as `gpu_failed`; the first review found it, and a Tier 1 test reads
  8193×8192 back. The device keeps wgpu's default buffer limit, as plan
  section 4.1 has it: an upload's largest plane, 2^27 pixels at 16 bits,
  is 256 MiB exactly.
- `StillRenderer` keeps `render_still`'s pipelines, slot and target for
  more than one still. `Depth::Linear` reads the linear target back as
  it is, for the heat map.

Measured on lavapipe (Mesa's llvmpipe; `crates/render/tests/render.rs`):
`render_still` against the reference is 49.6 to 52.7 dB at 8 bits and
58.9 to 59.0 dB at 10 and 12 bits, through every projection and a morph,
ten plane layouts, both ranges, BT.601, 709 and 2020 and three sitings,
with no channel off by more than 0.1; 89.6 dB at 16 bits; 83.9 to 87.9
dB for the LOD heat map (57.4 to 58.5, 69 and 63 to 78 before the
shaders rounded their f16 stores). Each floor is the measured PSNR less
3 dB. Negative controls: level 0 against trilinear is 22.6 to 43.8 dB,
and one siting against another 19.6 dB, against 52.5 for the right one.
A raised chroma column or row peaks within 0.001 of a luma texel of
where each siting's definition puts it (calibrated with luma, not the
renderer's chroma arithmetic, which the GPU and the reference share: a
mirrored offset passed every other render test). The mips match an area
mean computed independently exactly at 8 bits (its nearest code, ties to
even; to one code until the pass rounded, below), and exactly (its
nearest half) for deep planes unless the mean is within a millionth of a
tie; every 10-, 12- and 16-bit code ingests as
its nearest half; `round_f16` itself returns the nearest half of every
value tested (below); and the linear target holds the nearest half of
every grey level's EOTF. The upload bench's smoke run (640×320, 4 frames) shows a
steady allocator block count on both paths.

Why: as the plan's D29 says. Every format used is guaranteed on every
driver, and `R16Unorm` isn't renderable without adapter-specific
features, which would force a second, compute mip path. Rounded to
nearest, f16 keeps 10-bit within a quarter code and 12-bit within one;
truncated, as lavapipe's own conversion would leave it, the bounds are
half a code and two codes, which is why the shaders round. Capping the chain cuts a 5.7K frame's mip passes
from 23 or 34 to 11 or 16. Analytic gradients remove the seam and pole
spikes implicit derivatives give, and make the result independent of
the GPU's quads, so a CPU twin can check it. Anisotropy is
implementation-defined, so only the GUI uses it. One device function
keeps slice 5b's change to one place.

Limits: a 360° frame whose width isn't a multiple of its chroma
subsampling (an odd-width 4:2:0 frame, which AV1 and VP9 can code but
H.264 and HEVC can't, and which 360° cameras don't make) shows a chroma
step at the ±180° seam: its chroma texture repeats every 2^s · w_c luma
texels, one more than the picture, so chroma jumps half a chroma texel
where U wraps (the first review measured blue jumping 42 codes between
adjacent pixels of a 301-wide frame, against 3 at 300). The
comparison is on lavapipe only until slice 3b's Tier 2 tests; the floors are lavapipe's and may need recalibrating for another
Mesa. 16-bit sources lose their low 4 bits in f16. The goldens'
`passthrough_exact` (plan section 6) can't hold as written for limited
range through an f16 linear target, even with every store rounded to
nearest: flat fields at Y = 86, 159 and 165 come out 81, 166 and 174,
one code from round((k − 16) · 255 / 219), since those k lie within the
f16 error of a tie; full range is exact for every k. D32 revises that
criterion. Anisotropic output is checked only for building. An unchanged frame and view skipping the
projection is the viewer's (slice 7).

Revisit if: the upload bench's trigger holds on huginn or odin (the
belt becomes the default); a driver can't filter `R16Float`; or M7's
colour work needs `R16Unorm` behind the optional features.

*Updated in M1 slice 9 by odin's GUI (diag/gui-5k7):* the player's
upload thread now uses the belt (`UploadPath::StagingBelt`); the
`Uploader`'s own default stays `write_texture`. wgpu-core 30 holds the
queue's pending writes locked through `write_texture`, its staging
buffer made and the whole frame copied inside the lock, and egui-wgpu's
buffer writes and submit on the UI thread take the same lock, so the
UI waited for each upload's copy, which the bench's CPU time of the
upload alone can't see. In the window on the RX 7600, each UI pass's
own work (eframe's count) was 3.0, 6.4 and 4.6 ms at p50 with
`write_texture` on the noisy 5.7K 8-bit, 10-bit and the X5 pair, and
1.3, 1.5 and 1.3 with the belt; the frames presented went from 84%,
51% and 64% to 86%, 81% and 98%, the uploads' own CPU time the same
(3.5 to 6.9 ms). The belt's chunks are 64 MiB and reused once each
submit's work is done, which every submit's maintenance finds.

*Updated in M1 slice 3b:* the goldens (D32) hold this pipeline to
stored images, the reference and the analytic ideal, with every negative
control, and revise `passthrough_exact`'s criterion. They found that
lavapipe filters `R8Unorm` and `Rg8Unorm` textures to whole 8-bit codes,
which this entry's 8-bit PSNRs already include (D32). The Tier 2 tests
are written:

- `list_adapters_and_features` (`tests/adapters.rs`) notes every Vulkan
  adapter (its `AdapterInfo` with the PCI bus id, the timestamp period,
  the features of the plan's eight formats, its own features, downlevel
  flags and limits) and fails if one can't render into and filter a
  canonical format or copy into a scratch one. Its Tier 1 twin checks
  lavapipe the same way.
- `goldens_on_gpu_match_reference` and `goldens_on_host_llvmpipe`
  (D32).
- `bench_upload_5k7` (`tests/upload.rs`): for 8- and 10-bit 5760×2880
  frames, and an 8- and a 10-bit pair of 3840² frames (the X5's 8K is
  two 3840² streams), each laid out as the pooled download lays out a
  decoded frame (every plane's row rounded up to 256 bytes), both upload
  paths, 300 steps a run, paced two ways: waiting for each step, as a
  frame's display would, for the CPU time per step and the GPU time of
  the ingest and mips; and with two steps in flight, only polling, as
  the upload thread does with the slot ring's two ready slots. Each pace
  counts the steps that made or freed allocator blocks (the plan's
  second trigger), from the allocator's report taken while a step is in
  flight (its uploads returned, the GPU not done) and once it is done,
  with the block counts and the most memory reserved and allocated in a
  note, and a note per input says whether `write_texture` makes or frees
  blocks within a step. Then, on the 5.7K slots, the mips alone and the
  projection at 1920×1080 and 3840×2160, rectilinear 90° and a 300° tiny
  planet. Each row is D20's median and range over `SPHERECUT_BENCH_RUNS`
  runs after a warm-up, and a note says whether the CPU trigger holds
  for each 5.7K input. It runs on the GPU `SPHERECUT_ADAPTER` names, or
  the first one Vulkan lists, and skips without one, or when the name
  matches no adapter or a CPU one; a GPU that is there and refuses a
  device fails it. It needs at most about 1 GB on the GPU. Its Tier 1
  smoke run (640×320 frames, 320² pairs, 3 steps) replaces 3a's.

Where the bench differs from the plan: the pair comes at 10 bits too,
since 10-bit 8K is twice the bytes; the belt is 3a's
`UploadPath::StagingBelt` (above), not a test-side path; and a pair's GPU
row is per frame, since the uploader's timer returns its latest span,
the pair's second frame, which is the first one's size. Two more came
from the slice's review:

- **The allocator is read in flight too.** Once a step is done, wgpu-core
  has freed its `write_texture` staging, and gpu-allocator (0.28) the
  block it made for it, since it frees an emptied block unless it is the
  last of its memory type. Reports taken only then, as the bench's first
  version took them, count growth from one settled state to the next,
  never a block made and freed within a step, which is what the trigger
  names: on lavapipe a waited pair of 3840² NV12 frames settles in one
  64 MiB block and makes and frees a 128 MiB one every step, which that
  version reported as 0. A Tier 1 test
  (`the_bench_sees_a_steps_own_blocks`) shows the in-flight report holds
  a step's staging and, waited, sees the block come and go at every
  step; with two steps in flight the staging block never empties there.
- **The frames have the pooled download's stride.** `write_texture`
  copies a plane in one go only when its rows are as far apart as its
  own staging's, the row rounded up to the device's
  `optimalBufferCopyRowPitchAlignment` (wgpu-core 30, `queue.rs`; 128 on
  lavapipe), and the belt only when they are 256 bytes apart. With tight
  rows, as the bench's first frames had, a 5.7K NV12 plane's 5760-byte
  rows went to `write_texture` in one go and through the belt row by
  row; a decoded frame's 5888-byte rows go the other way round, as they
  now do. P010 at 5.7K and the 3840-wide planes are multiples of 256
  already. The plan (sections 3.5 and 4.4) and D30 said the pooled 256-byte
  stride gives `write_texture` its single copy: that holds only where
  the row is a multiple of 256 already or the device asks for 256
  (amendment 11). Copying row by row costs a memcpy per row of the same
  bytes.

*Measured on odin (RX 7600, RADV, Mesa 26.2.5) in PR #5 at be38fa4 and
PR #6 at 918d031:* `write_texture` makes or frees no allocator block
within a step at any input, so the block trigger doesn't hold. The CPU
trigger held for both 5.7K inputs at be38fa4 (NV12 4.12 ms a step,
against the belt's 17.39; P010 4.80, against 4.78) and holds at 918d031
for P010 alone (4.34, against 4.36; NV12 2.58, against 16.26), each time
through its 4 ms arm, never its 1.5 times, and the belt was never the
cheaper by more than 0.4%. Waited for, the belt's 5.7K NV12 step makes
or frees allocator blocks every time and costs six times
`write_texture`'s; two in flight it costs 3.68 ms, against 2.63. As
written, the trigger makes the belt the default where it costs as much
or more, which isn't what the trigger is for, so the default stays
`write_texture` until H1, which has huginn's numbers too and should
restate the trigger as the belt being cheaper.

*Updated 2026-10-30 by H1 on odin (PR #7, at 43abcda):* the belt was
never cheaper again. One step in flight, 5.7K NV12 costs 2.57 ms a step
with `write_texture` against the belt's 15.84, P010 4.31 against 4.32,
and the 3840² pairs 5.83 against 5.86 (NV12) and 9.26 against 9.31
(P010); two in flight the belt is dearer at every input but the NV12
pair (6.63 against 6.64), and `write_texture` makes or frees no block.
The CPU trigger is now the belt's CPU time under 0.9 times
`write_texture`'s, which `bench_upload_5k7` reports, and the block
trigger stands: the default stays `write_texture`, and huginn's H1 can
still turn the belt on. U2 (the VA surface downloaded straight into a
mapped belt chunk, m1-plan section 4.4) isn't needed on odin either:
its trigger is download plus copy over a third of a 30 fps frame, 11.1
ms, and with the download pool on huge pages (D30) 10-bit's Vulkan
Video download and `write_texture` take 5.0 and 5.9 ms at p50 (8-bit
2.6 and 3.0), on two threads, with nothing dropped. VA-API's own
download, 31 ms a 5.7K NV12 frame and 109 ms a P010 one, is far over
it, but that is the CPU reading the surface across PCIe, which U2
wouldn't remove; slice 5b's zero-copy would.

The review also found `round_f16` untested where it matters least and
inexact where no pass goes. No test reached its subnormal branch (no
10- or 12-bit code gives a half below 2^−14; 15- and 16-bit codes,
filtered edges into black and 12-bit limited range near black do), and
from 65520 up it returned 65536 or more, which isn't a half and which
lavapipe stored as the largest half, where IEEE rounding and
`readback::round_f16` give infinity. It now returns a signed infinity
there, so the store is exact at any magnitude, and a Tier 1 test
(`round_f16_is_the_nearest_half`, `tests/render.rs`) runs it alone on
every finite half of both signs, every midpoint between two of them,
each midpoint an f32 ulp either side and values far past the largest
half, into an `Rgba32Float` and an `Rgba16Float` target, against a
bit-level round to nearest even written in the test: none of the 254
976 values is off, where dropping the subnormal branch puts 6146 off and
dropping the infinity 12. No pass stores such values today, and no
golden moved. The ingest test now ingests every 16-bit code too: codes 1
to 3 are subnormal halves, and 65455 and 65519 are codes an f32 division
would round to the wrong side of a tie. The ingest's own subnormal
branch gives the same halves as its normal one for every code of 16
bits or fewer, so no ingest can show it is needed; it is kept for the
exactness it states.

*Updated after odin's third run (PR #5, at be38fa4):* the encode pass
rounds to its target's codes itself. On the RX 7600 (RADV, Mesa 26.2.5)
`passthrough_exact` found ten limited-range luma codes a code low
against the model of the chain: 74, 129, 135, 141, 153, 165, 208, 214,
220 and 226 (`hw-reports/odin-be38fa409e.md`). RADV exports a
fragment's output to an 8-bit unorm target by packing it to f16 toward
zero (`v_cvt_pkrtz_f16_f32`) before the colour block converts it to
unorm, and a half's step in [0.5, 1) is 2^−11, 0.1245 codes at 255, so
an OETF value that lay less than that above a tie came out below it.
Vulkan allows this: it asks for a conversion to nearest, and requires
only that an exact integer f · L converts to itself.

So `shaders/encode.wgsl` computes round(v · L) in f32 (WGSL's `round`,
ties to even) and returns k / L, with L the override constant `CODE_MAX`
from the output format (`encode::code_max`): 255 for `Rgba8Unorm` and
`Bgra8Unorm`, 1023 for `Rgb10a2Unorm`, and 0, no rounding, for any other
format, which suits a float target. A second override, `HALF`
(`encode::returns_half`), has it return the nearest half of that for
`Rgb10a2Unorm` and `Rgba16Float`. Any other unorm format, or an sRGB
one, is documented as wrong rather than refused, as before. k / L in f32
times L is k in f32 for every k of both depths, so a driver that
converts the f32 itself, multiplying in f32, has an integer, which
Vulkan requires it to keep, if the shader's division was correctly
rounded. WGSL doesn't promise that (it allows 2.5 ulp): divided as a
multiply by f32 1/255, 126 of the 256 codes come out up to 1.9e−5 of a
code off a whole one in f32 (a probe, not kept). A pack to f16 never
leaves an integer. Off an integer, Vulkan asks for the nearest code but
allows either of the two nearest, so nothing the shader returns makes
the store exact on every driver Vulkan's letter allows; what it can do
is keep the value far from a tie, so that a driver that converts to
nearest stores k whatever its arithmetic.
Packed toward zero, k / 255 lies less than 0.1245 codes below k, 0.375
codes or more from either tie. At 10 bits a half's step in [0.5, 1) is
0.4995 codes, and the branch's review found k / 1023 packed toward zero
as little as 0.0005 codes above the tie below k (at k = 1023, an f32 ulp
under 1; with the division's error of up to 3 ulp, 102 codes land within
0.1 codes of a tie), which only an exact conversion to nearest gives
back. Whether RADV packs its 10-bit exports so, as it does its 8-bit
ones, nothing here shows. The nearest half of k / 1023 lies within 0.25
codes of k, and no pack moves it, so the pass returns that. Into
`Rgba16Float` the pass returned the OETF unrounded, so the half stored
was the driver's choice (lavapipe's truncates); it now returns the
nearest half, as every other pass that writes f16 does. 8-bit targets
keep k / 255, exact for a driver that converts the f32. The model of the
chain in `passthrough_exact` now ends with that rounding rather than the
unorm8 store, and its bound is unchanged: the f16 linear target still
moves the OETF by at most 0.0547 codes, and the store no longer adds
RADV's pack. The integer target `PROGRESS.md` proposed (`Rgba8Uint` or a
storage buffer) wasn't needed, and egui's target stays the unorm one it
is.

Tested on lavapipe (Mesa 25.2.8, LLVM 20.1.2):

- `every_code_comes_through_the_drivers_export` (`encode.rs`, no GPU)
  emulates the export for every k at 255 and 1023, and each f32 within 3
  ulp of k / L (WGSL's division may be 2.5 ulp out): what the pass
  returns (k / 255, or the nearest half of k / 1023), unpacked and
  packed to f16 toward zero and to nearest, converts back to k, and lies
  within 0.1246 codes of k at 8 bits and 0.25 at 10, where k / 1023
  packed toward zero comes within 0.001 codes of a tie. Its control
  packs the unrounded values of `passthrough_exact`'s chain toward zero:
  exactly the ten codes odin measured come out a code low (129 is
  131.5735 codes, 131.4844 packed), and none of the 256 full-range ones.
- `the_encode_pass_writes_every_code` (`tests/render.rs`) encodes the
  nearest half of each code's EOTF into `Rgba8Unorm`, `Bgra8Unorm` and
  `Rgb10a2Unorm`: all 256 and all 1024 codes come back as themselves;
  into `Rgba32Float` the OETF comes unrounded, within 1e−5 of the CPU's.
  With the shader rounding to 255 whatever the format, 768 of the 1024
  10-bit codes come out otherwise. Into `Rgba16Float`, the OETFs of
  1024 values come out as their nearest halves (1020 compared, 4 lying
  within a millionth of a tie), where without `HALF` 471 of the 1020
  came out a half below.
- No golden image moved, and none was blessed again: the six stored
  PNGs of `goldens` and the four of slice 4's `pipeline_goldens` are
  identical at the build they were blessed on, `passthrough_exact`
  equals the model at all 512 fields, and `goldens_on_host_llvmpipe`
  passes here. lavapipe's own unorm8 conversion already gave the
  nearest even code to the f32 product v · 255, which is what the
  shader now computes: a probe of 20655 values within 40 ulp of every
  tie, 256 of them with the product on the tie, matched it at every
  value, where rounding the exact product differs at 128.

What this didn't show: RADV itself, until odin's fourth run (PR #6, at
918d031), where `passthrough_exact` gave limited k = 86, 159 and 165
one code off the formula, as lavapipe does, and nothing off the model.
The mip pass then still left its
`R8Unorm` and `Rg8Unorm` levels to the driver, which D32's emulation
found cost the RX 7600's wide views up to 15 dB; it rounds them itself
now (next).

*Amended 2026-10-28: the mip pass rounds its 8-bit means to codes.*
`shaders/mips.wgsl` summed each 8-bit texel's area mean in f32 from the
level above and returned it unrounded, so the store was the driver's
export. A 2×2 mean of codes is a whole code or a quarter, a half or
three quarters past one, so ties are common, and each level is made
from the one above, so a store that breaks them one way moves every
level further that way. RADV's export (above) stored a mean on a half
code, or less than 0.1245 codes above one, a code low: emulated on the
grid, 13674 of luma level 1's 131072 texels (D32 finds this is what the
RX 7600's wide views lost). lavapipe's, the f32 mean times 255 to the
nearest even code, put 3396 of them a code off the nearest code with
ties to even, more of them up than down. Vulkan allows both.

Now the pass works the mean out exactly in u32. Positions are scaled by
the destination size as before, so each overlap is an integer and the
mean is Σ ox·oy·code / (Sx·Sy). At 16384 a side that sum reaches
255 · 2^28, past a u32, so each row's h = Σ ox·code (at most 255·Sx) is
split into q·Sx + r as it comes, Q = Σ oy·q (at most 255·Sy) into
a·Sy + b at the end, and the mean is a + (Sx·b + R) / (Sx·Sy), R being
Σ oy·r, with a numerator under 2·Sx·Sy, 2^29 at most. The pass rounds
that to the nearest code k, ties to even, and returns k / 255, which by
the encode pass's argument (above) a driver that converts to nearest, as
Vulkan asks, stores as k: every f32 within 3 ulp of k / 255, as WGSL's
division may give, lies within 6e−5 codes of k, and packed toward zero,
as RADV packs it, less than 0.1245 codes below k
(`every_code_comes_through_the_drivers_export`). Vulkan's letter alone,
which takes only an exact integer to itself, doesn't promise k.
`reference::halve_codes` computes the same mean in u64 and rounds by the
same rule, bit for bit, where the reference took the f64 mean to the
nearest code with ties up (f64's `round`) before. The f16 path for deep
planes is unchanged: its mean is f32 and `round_f16` gives its nearest
half, as tested above.

Why ties to even: each level compounds the one above, so the rule's
bias matters more than any one texel. Against the grid's chain kept
unrounded (in f64), ties to even puts luma levels 1 to 5 a mean −0.001,
+0.003, +0.002, −0.018 and −0.019 codes off; ties up, the old
reference's rule, +0.106, +0.280, +0.485, +0.631 and +0.743; RADV's
export of the old means −0.105, −0.277, −0.476, −0.615 and −0.742;
lavapipe's +0.025, +0.068, +0.124, +0.147 and +0.200 (a probe made for
this amendment, not kept as a test). It is also the rule of every other
rounding in the pipeline (`round_f16`, the ingest and encode passes,
WGSL's `round`), and the one lavapipe's old stores were nearest to
(3396 of luma level 1's 131072 texels off it, 10612 off ties up), so it
moved the stored images least.

Tested on lavapipe (Mesa 25.2.8, LLVM 20.1.2), in `tests/upload.rs`:

- `eight_bit_mips_are_the_references_code_for_code` makes up to 8
  levels of noise NV12 frames at 256×128, 45×23 and 70×38 and of the
  grid at 1024×512 and 1002×502 (8 of luma and of chroma but at 45×23,
  6 and 5, and 70×38, 7 and 6, where the chain ends at 1×1), and every
  texel of every level of luma (R8) and chroma (Rg8) is `halve_codes`'s
  chain's, code for code. The grid
  at 1024×512 has 27879 ties at luma level 1. Its controls: the old
  pass through RADV's export, emulated, is off at level 1 of every
  frame (13674 texels of the grid's luma), and ties up is off in every
  frame (14008); the old pass through lavapipe's export is printed
  (3396).
- `eight_bit_mips_are_exact_at_the_largest_sizes` makes level 1 of a
  16383×2051 NV24 frame (Rg8 at full size), and 16384×2049 and
  2051×16383 grey ones, every code 128 or more, so each texel's sum
  passes a u32: every texel equals `halve_codes`'s, where the sum in a
  plain, wrapping u32 is off at every one.
- `mips_are_area_means_at_odd_sizes` now holds the 8-bit levels to the
  nearest code, ties to even, of an independent f64 area mean, exactly,
  where it allowed one code.
- The old shader fails all three (at 256×128 a luma texel came out 161
  for 160; 139 texels off at 16383×2051); one summing in a plain u32
  fails the largest sizes at all 8395775 texels; one rounding ties up
  fails all three (1100 texels off at 16384×2049).
- `eight_bit_means_round_to_the_nearest_code_ties_to_even`
  (`reference.rs`) checks `halve_codes` on quarters, halves and odd
  sizes by hand.

Six of the stored goldens and one of slice 4's changed (D32), where a
pixel reads level 1 or more. All nine CPU floors of the render goldens
rose, and of slice 4's four only `h264_full_range`'s (47.2 to 48.17
dB); the other three, and their PSNRs, didn't move. On the RX 7600 at
918d031 (odin's fourth run, PR #6) the CPU checks came out at 58.88 to
60.75 dB, the numbers D32's emulation gives for the fix, above its
prediction (56.11 to 59.78 dB). The pass costs more there: a 5.7K NV12
frame's mips take 1.01 ms of GPU time, against 0.62 ms at be38fa4 when
the stores were the driver's, and a 3840² pair's ingest and mips 0.89
ms a frame, against 0.59. P010's mips, on the f16 path, take 0.51 ms
either way.

*Amended 2026-11-11 (M3.8): 8-bit mips by a compute pass (D77).* A
slot's R8 and Rg8 planes can no longer be rendered to, which keeps
RADV's DCC off them after odin's wrong luma blocks, so their levels come
from `shaders/mips8.wgsl`'s compute pass into a buffer, and a copy into
each level. It takes this amendment's means from the same function
(`mean_codes`, shared with `fs_mip`), and a Tier 1 test holds it to the
render passes byte for byte at every level, down to 1×1; the stored
goldens didn't change. Deep planes keep the render pass.

*Updated 2026-11-11 (review-fix slice):* "Slice 5b replaces
`open_device` alone" no longer holds (F115). Every device but path B's
is still made in `gpu::open_device`, and on Vulkan, the only backend the
instance lists, that opens it through wgpu-hal's `open_with_callback`
too (`vkshare::open_plain`), adding only `VK_EXT_queue_family_foreign`
where the driver lists it, so that path A's acquire (D25) names the
foreign queue family on the headless, window and export devices as on
the shared one. It first refuses what wgpu's `request_device` refuses
before opening a device, which `create_device_from_hal` leaves to its
caller: an experimental feature the descriptor doesn't opt in to, and a
feature or limit beyond the adapter's. Path B's devices are
`vkshare::open_shared`'s, which add the video queues and extensions as
well. The stored goldens came out identical, and every measurement the
same, in three runs on lavapipe after the change.

*Updated 2026-11-14 (M3.7, D66):* the projection has two more fragment
stages, `fs_rig` for a lens pair and `fs_rig_strip` for the seam's
strips, in `shaders/rig.wgsl`, appended to the projection's module, and
the pipeline key gains the pass and the source kind. A pair binds the
rig beside the view at group 0 (`layouts::view_rig`, each
`LinearTarget`'s `rig_group`), block 0's slot at group 1, the sampler
with the caps uniform and the cap texture at group 2
(`layouts::sampler_caps`; the projector's caps-off groups until M3.20),
and block 1's slot at group 3. `fs_project`'s layout and bind groups
don't change. `StillRenderer`'s `render_blurred` and `render_yuv` take
`SourceFrames`, one frame or a pair with each lens's planes from its own
`PlaneSource`, and `render`, `render_imported` and `render_copied` stay
one-frame wrappers. A pair's lenses go into a slot each, by track, with
D77's mips, so nothing renders into a slot's 8-bit planes. D66 has the
rest.

*Updated 2026-12-04 by D71 (M3.14):* `render::upload::Columns` is a
`VideoPlanes` view of a frame's columns, `x0` to `x0 + width`, each
plane starting at its first column with the frame's stride: the crop of
a packed proxy's half, on the copy path as a frame of its own and on
path B through `Columns::buffer_planes`, which shifts the buffer's
planes to the half's first column. `upload_from_buffer`'s end check is
now wgpu's rule for a buffer-to-texture copy (`buffer_plane_fits`: the
offset plus bytes per row times one row fewer than the height, plus one
row's texels, with the offset a multiple of the plane's bytes per
texel), where it was bytes per row times the height: the LRV's right
half's chroma plane ends at 2,236,288 bytes in the Copier buffer's
2,236,416, and the old formula gave 2,237,248 and refused it
(`the_lrvs_right_half_ends_inside_the_copiers_buffer`, which since the
fix round reads the end by rows from the crate's own chroma plane
beside `buffer_plane_fits`' accepts; property
`columns_are_their_cut_outs_row_for_row`, whose layouts gained a planar
4:2:2 one in the fix round, so that a column step taken from the
vertical subsampling fails it, as the GPU test's I422 views do). Each half goes into a slot
of its own, so this entry's bleed can't cross the halves:
`lrv_packed_vs_pair` (the goldens' `dfish_view_rows`) draws the packed
picture's halves as the unpacked pair bit for bit, and its control, one
slot with rects, bleeds 101.50 LSB across them.

## D32. Golden images

*2026-10-24, M1 slice 3b. The M1 plan's D30 (section 6), adjusted to
what was built; it holds the renderer of D31 to stored images, its f64
reference and the analytic ideal.*

What:

- **One test runs every row.** `crates/render/tests/goldens.rs` has a
  function per row of plan section 6's table, and one test, `goldens`,
  runs them in order on lavapipe (`AdapterChoice::Cpu`, with
  `DeviceType::Cpu` asserted), from synth's in-memory planes, with
  `Filter::Isotropic` throughout. It gathers every failure, each naming
  the adapter and Mesa's `driver_info`, and fails once with the list.
  Six rows store an image (`rect_forward`, `rect_ypr`, `fisheye_180`,
  `fisheye_360`, `stereo_tinyplanet`, `morph_half`: 8-bit PNGs in
  `crates/render/tests/goldens/`); the other fourteen check without one.
  The plan's `mips_area` row is slice 3a's
  `mips_are_area_means_at_odd_sizes` in `tests/upload.rs` (45 to 22 and
  23 to 11, R8, Rg8, R16Float and Rg16Float, against an independent area
  mean), which covers it whole. The set is 368 kB, 329 kB of it PNGs
  (the plan guessed 0.5 MB). The decode-to-render goldens through
  `spherecut frame` (`crates/cli/tests/frame.rs`) are slice 4's.
- **The manifest** (`goldens/manifest.json`, schema
  `spherecut.goldens/1`) has an entry for every row, image or not: the
  adapter, driver and `driver_info`, the LLVM version, the wgpu version
  (read from `Cargo.lock`), the commit checked out when it was blessed
  (HEAD, so the commit before the one that adds the blessing), the date,
  the command that regenerates it, the source (pattern, size, layout,
  range, matrix, siting) and the FNV-64 of its planes' rows without
  padding, the view (projection, field of view, yaw, pitch, roll, the
  quaternion, the filter, a morph), the PNG's FNV-64, every threshold,
  and every number the row measured, its controls' among them. A row
  that renders more than one source, or through more than one view,
  records each of them, as a list in the row's order
  (`passthrough_exact` has two sources and eight views), and a row whose
  entry lacks a source, its hash or a view fails.
- **The rules:**

  | Against | Rule |
  |---|---|
  | the stored PNG, at the adapter, `driver_info` and source hash it was blessed at | identical pixels |
  | the stored PNG, another driver build | PSNR ≥ 48 dB, SSIM ≥ 0.995 (BT.709 luma, 11×11 Gaussian), at most 4 pixels with a channel more than 4 LSB off, and none more than 8 LSB off (amended 2026-10-28, below) |
  | a source whose planes hash otherwise | "the synthetic source changed", with both hashes; the render isn't compared |
  | `reference::render_trilinear` (f64) | PSNR ≥ the floor calibrated at blessing (measured − 3 dB, never below 36 dB), on a GPU too (amended 2026-10-28, below); and no channel more than 0.1 off |
  | `synth::render_view_ideal` | over the pixels the analytic LOD puts 2.5 levels down or more, at least 1000 of them: PSNR ≥ the floor calibrated at blessing (measured − 1 dB), and at least 3 dB above the level-0 control |
  | a roll twin (seam and poles) | no pixel more than 2/255 apart; the implicit-LOD control over 100 such pixels |
  | the same picture in the other matrix (`matrix_601_709`) | the BT.601 and BT.709 codings' renders at least 40 dB apart |
  | the same smooth chroma at 4:4:4 (`siting_left_center`) | each siting at least 45 dB from it, and 10 dB nearer than tagged as the other |

  Every other row's thresholds are the plan's (its table), and its
  controls must clear the bounds below. A bound the plan gives as "over"
  is strict: 100 bad pixels, or 10 LSB, fails it.
- **Blessing.** `SPHERECUT_UPDATE_GOLDENS=1 cargo test -p
  spherecut-render --test goldens` runs every row and writes the PNGs
  and the manifest only if all of them pass, every control failing as it
  should; otherwise it panics with "refusing to bless", lists what
  failed and writes nothing. It removes PNGs no row wrote. A floor
  calibrated at blessing goes into the manifest and every later run
  reads it from there; a row whose floor is missing fails with the
  command to run. A blessing compares each floor it calibrates with the
  one blessed before, prints every floor as old → new on the terminal
  (past the test harness's capture), and fails a floor that would drop
  by more than 0.5 dB, naming it and the opt-in:
  `SPHERECUT_UPDATE_GOLDENS=lower` lets it. A failing run writes
  `<row>-<what>-{got,want,diff}.png` (the difference ×16) into
  `golden-diffs/` in the cargo target directory, which each run clears
  first.
- **The harness's own tests**, Tier 1, beside it: the drift rule on made
  images (one LSB everywhere is 48.13 dB, which passes between builds
  and fails at the same one; half a pixel's shift fails; four pixels 5,
  5, 6 and 8 LSB off pass, two channels of one pixel count once, and a
  fifth pixel, or one pixel 9 off, fails with its count and maximum in
  the message); a blessing into a scratch directory with one failed row
  writes nothing, and a clean one then passes a plain run, identical; a
  blessing over a floor blessed 0.4 dB higher goes ahead, over one 2 dB
  higher refuses, names the floor and the opt-in and writes nothing, and
  with the opt-in lowers it; an "over" bound fails at the bound; a
  changed source hash is exactly one failure, the synthetic-source one
  with the driver build in it, and one pixel a step off fails as not
  identical and writes its diffs; the passthrough model and its bound
  (below); the two Tier 2 paths on lavapipe (the other-driver one with
  its golden then changed: one pixel a step off passes it and fails the
  exact rule, five pixels 5 LSB off fail it by the count); and telling
  driver builds apart. Each blesses into a scratch directory of its own,
  which it removes when it passes and keeps, with its diffs, when it
  fails. The Tier 2 paths' tests ran on `tests/goldens` at first, and
  the blessing command runs them beside `goldens`, which rewrites it:
  after a change, they read it halfway through the rewrite and failed
  the command (exit 101) although it had written everything. The
  other-driver rule's fault test (below) read the stored PNGs too, and
  in a blessing compared the images being replaced with the new renders,
  failing the command the same way (the branch's review reproduced it
  with a stored image changed, under a private mount); it now renders
  the views itself. No Tier 1 test but `goldens` reads `tests/goldens`.
- **Tier 2.** `goldens_on_gpu_match_reference` runs every row on each
  GPU Vulkan lists (or the one `SPHERECUT_ADAPTER` names) against the
  CPU and ideal references and the controls only, never against the
  PNGs, and notes each row's numbers for the hw-test report. It skips
  with "no GPU: Vulkan lists only …" when there is none, or when
  `SPHERECUT_ADAPTER` names no adapter there or a CPU one; a GPU that is
  there and refuses a device fails it.
  `goldens_on_host_llvmpipe` runs the whole set on the machine's own
  llvmpipe by the other-driver rule whatever its build, and notes the
  drift. Both hold the rows to the floors lavapipe was blessed with
  (amended 2026-10-28, below: a lower floor for a GPU's CPU checks came
  and went with the mip pass's rounding).

Measured at blessing (lavapipe, Mesa 25.2.8, LLVM 20.1.2; the manifest
has every number; as blessed again on 2026-10-28, after the mip pass
rounded its 8-bit means, below). Each control clears its bound:

| Row | Check | Control (bound) |
|---|---|---|
| the six stored views | CPU 51.15 to 53.25 dB, no channel more than 0.016 off | |
| `rect_ypr` | the red F's centre, the prime meridian at 40° N and the equator at 50° E where the convention's words put them | each angle's sign turned moves F's centre off red: 3 of 3 (3) |
| `fisheye_360` | 7888 pixels past θ = π, all black (`fisheye_180` has none) | |
| `stereo_tinyplanet` | ideal 30.7 dB on 2600 pixels | level 0 23.9 dB, 6.8 dB below (3 dB) |
| `seam_quad` | 0 bad pixels (at most 1 LSB apart) | implicit LOD: 288 (over 100; lodprobe 504) |
| `zenith_quad`, `nadir_quad` | 0 | 186 and 186 (over 100; lodprobe 344) |
| `tinyplanet_pole` | 0 | 178 (over 100; lodprobe 192) |
| `shimmer_tinyplanet` | RMS change 7.3 LSB a frame against the ideal's 19.7; ideal 25.3 dB on 10044 pixels | level 0 changes 5.0 times the ideal's (3), and is 14.3 dB further from it in the worst frame (3 dB) |
| `shimmer_fisheye360` | 2.2 against 30.2; 19.5 dB on 28532 pixels | 3.3 times, 9.3 dB |
| `tenbit_ramp` | P010 and `yuv420p10` identical, no step down, within 0.14 10-bit codes of the CPU | |
| `layout_invariance` | NV12 and I420, each at three strides: 6 renders identical | |
| `passthrough_exact` | full range: every k; limited: as the model says, with 86, 159 and 165 one code off the formula | |
| `range_full_vs_limited` | 10-bit: 1 LSB apart (8-bit: 4) | full decoded as limited: 22 LSB (over 10; 8-bit: 21) |
| `matrix_601_709` | 601 53.3 dB, 709 53.2 dB from the CPU; the two renders 46.3 dB apart (at most 13 LSB) | 601 decoded as 709: 30.8 dB, 19.5 dB under its floor (10 dB) |
| `siting_left_center` | stripes, 10-bit: Left 0.56 and Center 0.52 LSB from the CPU (8-bit: 1.99, 1.76); smooth chroma: Left 51.4 and Center 51.5 dB from its 4:4:4 truth | stripes, Left decoded as Center: 53 LSB (over 10; 8-bit: 55); smooth chroma, each tagged as the other: 33.9 and 34.1 dB, 17.5 and 17.4 dB further (10 dB) |
| `crop_half` | 12096 pixels outside the cover, all black; CPU 54.6 dB | |
| `lod_heatmap` | levels within 0.002 of `uv_footprint`'s | |

Three blessings in a row wrote the same bytes, and the whole test takes
about 7 s here.

Where this differs from the plan, from the evidence:

- **The ideal comparisons cover only pixels at λ ≥ 2.5** (luma's
  analytic LOD before clamping, from `reference::lod_map`). Over a whole
  view, isotropic trilinear isn't nearer the ideal than level 0: on the
  tiny planet's grid it is 28.5 dB against level 0's 29.0, and its
  shimmer frames give a worst margin of 2.3 dB, with level 0 changing
  only 1.33 times as much as the ideal from frame to frame, so neither
  of the plan's margins holds. Where minification is mild, trilinear
  blurs more than the box-filtered ideal (it blends in the next level),
  and level 0's bilinear tap reads most of what lies under the pixel, so
  it neither aliases nor blurs. By threshold, on the tiny planet:

  | λ at least | Pixels | Trilinear | Level 0 | Margin | Shimmer: level 0's change over the ideal's, worst margin |
  |---|---:|---:|---:|---:|---|
  | (all) | 65536 | 28.54 dB | 29.01 dB | −0.47 dB | 1.33 times, 2.28 dB |
  | 1 | 19204 | 29.67 | 28.07 | 1.60 | 1.39, 2.57 |
  | 2 | 5204 | 26.89 | 24.10 | 2.79 | 2.45, 8.12 |
  | 2.5 | 2600 | 30.72 | 23.86 | 6.85 | 5.00, 14.31 |
  | 3 | 1244 | 30.48 | 23.08 | 7.39 | 11.07, 19.32 |

  (the grid with 8 samples a side, which 16 or 32 move by under 0.2 dB;
  the shimmer on the checker with 16, whose pixel counts differ). From λ
  = 2.5, a footprint of 5.7 texels of which level 0's tap reads 4 of the
  32 or more under the pixel, level 0 must alias, and both margins hold
  with room. The 360° fisheye at 192² is minified that far wherever it
  shows anything. A shimmer row compares the pixels minified that far in
  all 8 frames, so that its RMS change measures the flicker of detail
  too fine to show, not the motion of the detail the view resolves. A
  pixel with a corner past θ = π is left out too: it is black in the
  render and the control and partly black in the ideal, and only
  dilutes the comparison (8332 of the fisheye's 36864).
- **The ideal floor is measured − 1 dB.** The plan gave a per-view
  floor without a margin. The ideal is the pattern itself, so the PSNR
  against it moves with filtering, not with a GPU's rounding; a 1 dB
  drop is lost detail or a new alias.
- **Range and siting are asserted at 10 bits, with 8 bits recorded.**
  lavapipe filters `R8Unorm` and `Rg8Unorm` textures in 8-bit fixed
  point: a magnified 0-to-255 edge read back at 16 bits is within 0.035
  of a whole 8-bit code at every pixel, where the f64 reference has
  fractions (121.85, 110.51 and 99.18 against the GPU's 121.99, 110.99
  and 100.00). With the two codings' own rounding on top, an NV12
  full-range and limited-range pair comes out 4 LSB apart (4:4:4 too),
  and the siting stripes 1.99 (Left) and 1.76 (Center) LSB from the CPU,
  past the plan's 2 and 1. Deep sources' f16 planes are filtered in
  floating point, and P010 gives 1 LSB, 0.56 and 0.52. So these rows
  hold P010 to the plan's thresholds, record NV12's numbers, and assert
  the controls on both. Every other row's 8-bit sources are held to the
  PSNR floors D31 measured, which already include this.
- **`passthrough_exact`'s criterion is revised**, as D31 said it had to
  be. Limited range maps k to (k − 16) · 255 / 219, whose fraction is
  r / 219 with r = 36 (k − 16) mod 219, so it never ties; but the f16
  linear target moves a value by up to 2^−11 of itself, which the OETF
  turns into at most (1.055 / 2.4) · 2^−11 of full scale, 0.0547 codes.
  The row now holds that:
  - full range comes out k for every k;
  - every field, in both ranges, equals an independent f64 model of the
    chain (Y′ by H.273, the sRGB EOTF, the nearest half with ties to
    even, the OETF, and the encode pass's rounding to the nearest code,
    which the unorm8 store keeps; D31), or its other candidate where
    f32's error could tip a tie (no field here);
  - limited range comes out round((k − 16) · 255 / 219) except where
    that lies within 0.0547 codes of a tie, and is then at most one code
    off.

  Measured: 512 fields, 0 off the model, full range exact, and limited
  k = 86, 159 and 165 one code off (81, 166 and 174), each 0.0068 codes
  from a tie; 19, 92 and 232 are as near and come out as the formula
  says. A rectilinear view can't put one texel on each pixel across a
  whole equirect, so the fields are 16 texels wide in a 4096×16 NV12
  frame, seen through eight 45° views around the equator at 512×8,
  about a texel a pixel at their centres, so only levels 0 and 1 are
  read; a pixel counts where every tap at both levels lies in one field.
  The model ended with the unorm8 store to nearest until odin's third
  run, where RADV's export, which packs to f16 toward zero first, put
  ten limited codes a code low against it and three of them outside the
  bound; the encode pass now rounds to codes itself (D31), and the
  model, its numbers and the bound are otherwise as they were.
- **Seam and pole placement.** The seam view's yaw (179.55°) puts u's
  wrap between columns 128 and 129, whose centres 128.5 and 129.5 share a
  quad, on every row; the CPU asserts that before rendering. At pitch ±90
  exactly the pole would fall at the image's centre, a corner between
  four quads, so each pole view is turned until the pole is at the
  centre of the quad from (128, 72) to (129, 73) (pitch ±88.90° at
  256×144), or (128, 128) to (129, 129) for the tiny planet (pitch
  −85.28° at 256²), asserted on the CPU to 1e−12.
- **No channel more than 0.1 off the CPU**, beside the PSNR floor, as
  3a's render tests have it: a seam column or a misplaced rim barely
  moves PSNR.
- **The colour rows have truths outside render's colour code.** The plan
  holds `matrix_601_709` and `siting_left_center` to the CPU reference,
  which builds its colour from the same `color::fold` and
  `color::chroma_transform` as the GPU's uniform. With BT.601 and BT.709
  swapped inside the fold, or Left and Center inside `chroma_transform`,
  both rows passed (the siting row with its two numbers traded), and a
  blessing rewrote the PNGs; only the stored images, for the matrices
  `stereo_tinyplanet`'s ideal, and `color.rs`'s unit tests failed (the
  slice's review found it). So `matrix_601_709` also holds the two
  codings' renders to each other: synth codes the same picture with
  core's Kr and Kb, so they agree whatever render does with either, and
  a swap in the fold takes them from 46.3 to 24.6 dB. And
  `siting_left_center` also renders red and blue swinging smoothly
  against each other (32 texels a period), coded at 4:2:0 with each
  chroma sample taken from the pattern where H.273 puts that siting's
  sample, its Y′CbCr written out in the test from H.273, against the
  same pattern coded at 4:4:4, where no siting applies; with Left and
  Center swapped in `chroma_transform`, each siting falls from 51.4 to
  33.9 or 34.1 dB and comes out 17.5 dB further from the truth than
  tagged as the other. Both swaps now fail a plain run, and the
  blessing. The CPU comparison still shares the colour fold: it shows
  the GPU computes what render's colour code says, not that the code is
  right, which these truths, `color.rs`'s unit tests (they code colours
  by H.273's own formulas) and slice 4's swscale cross-check show.
- **A blessing won't lower a floor by more than 0.5 dB unasked.** The
  plan calibrates at blessing; done that way alone, a blessing never
  read the floors it replaced, so only the 36 dB floor and the 0.1
  channel check stood between a worse render and a lower floor. With the
  matrices swapped in the fold, `stereo_tinyplanet`'s ideal fell to
  27.98 dB and failed its 29.71 dB floor in a plain run, and a blessing
  set 26.98 and wrote. At one driver build a floor comes out the same at
  every blessing, so a drop past 0.5 dB is a render that got worse or
  another driver build, and `SPHERECUT_UPDATE_GOLDENS=lower` says it is
  meant; the same swap now makes the blessing refuse on that floor, as
  well as on `matrix_601_709`. Rising floors are written as they come.
- **`rect_ypr`'s markers** are placed from the convention's words (yaw
  turns right about the world's up, pitch looks up about the camera's
  right, roll turns the camera clockwise as seen from behind; +X right,
  +Y up, −Z forward), not from `sphere::orient`, and its control turns
  each angle's sign in turn.
- **The manifest has the checks too**, not only the images, so every
  threshold and control is in one file.
- **Identical pixels, not bytes**: the stored PNG is decoded and
  compared pixel for pixel, so a change in the image crate's encoder
  doesn't fail every row; the PNG's own hash is recorded.
- **`layout_invariance` uses an 1100×550 source**, so that no row is a
  multiple of 64 or 256 bytes already, and asserts that every plane
  really is padded; at 1024 wide both strides would be the rows' own.
  `crop_half`'s 180° panorama is the grid's middle 512×512.
- **`render_view_ideal`** samples the pattern itself at frame 0, n × n
  points a pixel (8 for the grid, 16 for the checker, whose cells a
  minified pixel covers dozens of), with black where the view shows
  nothing; it deals rows to threads in turn, and its result doesn't
  depend on how many there are.
- **On a GPU** the Tier 2 test runs on every GPU Vulkan lists, not one,
  so that a machine with two (a laptop with a discrete card) checks
  both; huginn, odin and the Framework have one each.
- **render and testkit build at opt-level 2 in dev profiles.** The f64
  reference, the LOD map, the ideal and the metrics run per pixel: at
  opt-level 0 the goldens took 16.9 s, at 2 they take 8.0 s (an idle
  machine). Rust has no fast-math, so the results are the same at any
  level and the goldens don't move.

Why: as the plan's D30 says. A golden that passes a broken
implementation is worse than none: at yaw 179.85° or 180° the seam falls
between quads and implicit LOD shows nothing, so each seam and pole row
puts its discontinuity inside a quad and shows, by its control, that it
can see the line. Exact matching catches any change on the reference
box, and tolerances absorb other Mesa builds. The source hash keeps
synth or libm drift from passing as a render change. WGSL's loose
transcendental functions make GPU-to-CPU error grow toward the rim, so
tolerances are measured, not assumed. The metrics are testkit's own,
with no dependencies: dssim is AGPL-3.0, and image-compare pulls in
rayon for two functions.

Limits: the floors, the identical rule and the 8-bit numbers are
lavapipe's, at Mesa 25.2.8 with LLVM 20.1.2. A Mesa update on this box
changes `driver_info`, and the stored images are then held by the
other-driver rule until blessed again. On a GPU the rows are held to
lavapipe's calibrated floors, which a driver's own `atan2` and `asin` may miss near the rim
(the plan's lodprobe measured 40.8 to 55.8 dB, falling toward it); the
report's notes then say by how much. The NV12
range and siting numbers are recorded, not asserted. A blessing writes
the commit and date it was made at, so blessing again on another day
changes the manifest, though no image. The 0.5 dB rule holds a floor
against the one blessed before it, not against the first, so blessings
that each lower a floor by less than that can walk it down; the
manifest's diff shows each step.

Revisit if: a GPU misses a floor in `goldens_on_gpu_match_reference`
(the RX 7600 did at be38fa4, from the mip pass's 8-bit stores, since
fixed: below; at 918d031 it clears every floor by 8.57 dB or more); a
Mesa build
filters unorm8 in floating point (the 8-bit range and siting can then be
asserted); or a control comes near its bound (`shimmer_fisheye360`'s
3.26 times is the nearest, against 3).

*Updated in M1 slice 4*, with the pipeline goldens of plan section 6
(`pipeline_goldens` in `crates/cli/tests/frame.rs`, its PNGs and
manifest in `crates/cli/tests/goldens/`, 320 kB). Each row encodes a
file, runs `spherecut frame` on it (decoding in software, rendering on
lavapipe) and holds the PNG to the rules above: identical pixels at the
driver build and source hash it was blessed at, the other-driver rule
elsewhere, and `frame --reference` on the same file at a floor
calibrated when blessing (measured − 3 dB, never below 36 dB, no
channel more than 0.1 off). The source hash is FNV-64 over the first
decoded frame's planes. Blessing is `SPHERECUT_UPDATE_GOLDENS=1 cargo
test -p spherecut-cli --test frame pipeline_goldens`, with the same
refusals and the same 0.5 dB rule, and a plain run fails if the
manifest lacks a number the run measured. Measured at blessing
(`h264_full_range` as blessed again on 2026-10-28, after the mip pass
rounded its 8-bit means; it was 50.2 dB, 0.016, floor 47.2 dB before):

| Row | Source | Check | Measured (bound) |
|---|---|---|---|
| `hevc10_lossless` | the grid, x265 lossless 10-bit 4:2:0, decoded as `yuv420p10le`; yaw 30, pitch 20, roll 10, 16-bit PNG | stored; CPU | 90.0 dB, 0.0005 at most (floor 87.0 dB) |
| `h264_full_range` | the grid, full-range H.264; 180° fisheye | stored; CPU | 51.2 dB, 0.012 (floor 48.2 dB) |
| `nv12_vs_yuv420p` | the grid as rawvideo NV12 in Matroska, and as `yuv420p` | stored; CPU; the two renders identical | 51.2 dB, 0.012 (floor 48.2 dB); identical |
| `yuv422p10_full_chroma` | flat luma, Cb and Cr swinging ±160 codes from each row to the next, x265 lossless 4:2:2 10-bit; with its 4:4:4 twin and a 4:2:0 coding, which can only hold their mean | stored; CPU; the twin within 1 LSB; the 4:2:0 control over 10 | 62.9 dB, 0.004 (floor 59.9 dB); twin 0 LSB; control 85 LSB |
| `swscale_cross_check` | 4:4:4 pictures of 16-texel flat blocks of 128 in-gamut colours, x265 lossless, at BT.601 and BT.709, limited and full, 8 and 10 bits | frame against swscale (`media::encode::swscale_rgb48`, the matrix and range passed with `sws_setColorspaceDetails`), and against the exact conversion | at most 1 LSB from swscale in all 8 (bound 1); 0.51 to 0.60 LSB from exact (bound 0.75); controls 28 to 30 LSB with the other matrix, 18 to 20 with the other range (over 1); 60352 pixels |

Where this differs from the plan, from the evidence:

- **The swscale cross-check's view and units.** The plan compares
  through "an identity view at level 0"; `frame` has no identity view
  and no way to ask for a level. A 360° fisheye at 512² magnifies the
  256×128 source at every latitude up to 45°, so the analytic LOD is 0
  there, and the check takes only the pixels at |latitude| ≤ 45° whose
  bilinear taps lie inside one block (3 texels from its edge), where
  filtering can't mix colours: 60352 of them. Within 1 LSB holds
  between 8-bit codes, the PNG's against swscale's RGB48 rounded to 8
  bits. Unrounded, swscale's RGB48 was 1.32 to 1.46 LSB from the render
  when the check was built: its fixed-point coefficients are off the
  exact conversion by more than the render's own rounding. So the render
  is also held to the exact conversion, in f64 from H.273's formulas in
  the test itself, within 0.75 LSB (the 8-bit store's 0.5 and the f16
  target's error, D31): a stronger check than swscale's, which keeps
  swscale as an independent second opinion on the matrix and range.
- **The NV12 row's source is rawvideo in Matroska.** A software decoder
  gives `yuv420p`, never NV12, so the NV12 decode is FFmpeg's rawvideo
  decoder reading NV12 planes. The two renders must be identical, as
  the plan says.
- **The 4:2:2 row's check** is the plan's "at full chroma resolution"
  made testable: its render must be its 4:4:4 twin's within 1 LSB (0
  measured), and the 4:2:0 control, which can't hold chroma that changes
  every row, must miss by over 10 LSB (85).
- **The Euler table's pole rows** (plan section 12.1, `the_euler_table`)
  can't be white and black at the centre pixel. Looking straight up or
  down, that pixel is the pole itself, where the equirect's columns
  meet: the analytic LOD there reads a level whose texels span 90° of
  longitude, and isotropic trilinear filtering blends the U disc with
  the grid round it to a neutral grey, 0.72 for U and 0.28 for D, as the
  f64 reference does. The rows assert a neutral centre (channels within
  2/255), above 0.6 for U and below 0.4 for D; and
  `the_markers_round_a_fisheye_turn_with_the_camera` checks the
  markers round the poles in a 200° fisheye looking up and down (B, F,
  L and R where the convention puts them), as well as amendment 10's
  `--roll 90` (U on the left) and `--roll -90`.

Revisit if: a GPU's filter or a change of the LOD rule moves the poles'
greys (the fisheye test's 0.72 and 0.28 are within 0.05), or a swscale
release lands within 1 LSB unrounded, which would let the cross-check
compare RGB48 directly.

*Amended 2026-10-28, after odin's third run (PR #5, at be38fa4,
`hw-reports/odin-be38fa409e.md`).* Two golden tests failed there, for
three reasons, and branch `m1/goldens-hw` settles each: RADV's colour
export moved `passthrough_exact`'s codes, so the encode pass now rounds
to codes itself; RADV's export of the 8-bit mip levels, whose rounding
the mip pass left to the driver, cost the wide views up to 15 dB
against the CPU reference, so the mip pass now rounds its means to codes
itself, exactly, as the reference does (D31), and a GPU is held to
lavapipe's floors (a lower floor for a GPU, from the RX 7600's
numbers, stood in for that fix for a while and is gone); and LLVM 22's
llvmpipe put one stored image 5 LSB off, so the other-driver rule now
counts the pixels past 4 LSB rather than failing on one. The branch's
review found what each passage below marks as its own: a race with
blessing, the encode pass's margins at 10 bits and into f16, a Tier 1
assertion tied to one lavapipe, a test that couldn't tell two rules
apart, and numbers and claims these docs had wrong.

**The encode pass rounds to codes.** On the RX 7600 (RADV NAVI33, Mesa
26.2.5) `passthrough_exact` found 11 limited-range codes one code off
round((k − 16) · 255 / 219), where the model of the chain predicts 3
(86, 159 and 165): 10 came out a code low against the model (74, 129,
135, 141, 153, 165, 208, 214, 220 and 226), and 3 of those (129, 135 and
208, at 131.5753, 138.5616 and 223.5616 codes exactly) lay outside the
bound of 0.0547 codes the f16 linear target allows. RADV exports a
fragment's output to an 8-bit unorm target by packing it to f16 toward
zero first, and a half's step in [0.5, 1) is 0.1245 codes at 255, so a
value less than that above a tie came out below it. Vulkan allows this:
it asks for a conversion to nearest and requires only that an exact
integer f · L converts to itself. So `shaders/encode.wgsl` now rounds to
the target's codes in f32 and returns k / 255, which packed toward zero
lies less than 0.1245 codes below k, so a conversion to nearest gives k
back. For `Rgb10a2Unorm` it returns the nearest half of k / 1023, within
0.25 codes of k however it is packed: k / 1023 itself, packed toward
zero, came within 0.0005 codes of a tie (the branch's review; D31). Into
`Rgba16Float` it returns the OETF's nearest half, as every pass that
writes f16 does. The model of the chain ends with that rounding rather
than the unorm8 store, and the bound is unchanged. A test emulating the
pack on the unrounded values gives exactly the ten codes odin measured
off the model, and none once rounded. No stored image moved and none was
blessed for it: lavapipe's store already gave the nearest even code to
the f32 product, which the shader now computes. Why in the shader, not
in the test's model: with the rounding in the shader a driver that
converts to nearest, as Vulkan asks, writes the CPU reference's codes
whether it packs to f16 first or not, with no integer target; a model widened to
RADV's pack would accept a code low on every driver. Vulkan guarantees
the exact code only where f · L is an integer: in f32 it is for k / L
correctly rounded, which WGSL doesn't promise, and for a packed value it
isn't (D31).

**The wide views on a GPU.** On the RX 7600, at be38fa4,
`goldens_on_gpu_match_reference` measured `fisheye_360`'s CPU check at
44.67 dB, under its 46.59 dB floor, and `fisheye_180` and
`stereo_tinyplanet` at 47.78 and 51.45 dB, under lavapipe's 50.01 and
51.90; every other CPU check came out higher than on lavapipe. PROGRESS
took the losses for the GPU's filtering precision. An emulation says
otherwise: they were what RADV's export made of the mip pass's 8-bit
stores (D31), measured against a reference whose own 8-bit mips ran
high.

`the_wide_views_lose_to_the_mip_stores_not_the_filter` (Tier 1)
renders each CPU check through `Emulation`, the reference with its
filter and its 8-bit mip stores held as a GPU might hold them, rounds
the result to codes as the encode pass does, and compares it with a
reference, as a GPU's CPU check does. At f64 it is the reference, to
1e−12 at every check. The filter can hold its bilinear fractions, its
LOD and its blend weight between levels in fixed point, to nearest or
toward zero, and each filtered 8-bit value to codes. An 8-bit level can
be stored (`MipStore`) as the pass and the reference make it now (the
exact mean of the codes to the nearest code, ties to even, D31), as
RADV's export stores that code, as the reference stored it at be38fa4
(the f64 mean to the nearest code, ties up), or as the pass's unrounded
f32 mean came out of lavapipe's export (times 255 to the nearest even
code) or RADV's (packed to f16 toward zero, then to the nearest code).
The RX 7600 was measured against be38fa4's reference, so the test
measures be38fa4's filters and exports against that one (a filter in
f64 is that reference rounded to codes), and gives every number in this
table, made then, to the hundredth but the lavapipe columns, which are
lavapipe's then. Measured at be38fa4, in
dB (the four filter columns with 8-bit fractions and LOD; RADV's
export with the 8-bit blend; lavapipe's filter with it too, each
filtered value held to codes, and its export):

| Check | RX 7600 | Filter in f64 | Blend 8 | Blend 6 | Blend 4 | Blend 4 toward zero | RADV's mip export | lavapipe | lavapipe's filter and export |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `rect_forward` | 58.55 | 59.16 | 59.10 | 59.06 | 58.23 | 56.98 | 58.79 | 53.14 | 53.53 |
| `rect_ypr` | 58.04 | 58.96 | 58.91 | 58.81 | 57.79 | 55.61 | 58.37 | 53.20 | 53.58 |
| `fisheye_180` | 47.78 | 58.93 | 58.89 | 58.73 | 57.26 | 54.29 | 48.09 | 50.01 | 49.89 |
| `fisheye_360` | 44.67 | 59.98 | 59.94 | 59.79 | 58.13 | 55.52 | 44.84 | 49.60 | 49.01 |
| `stereo_tinyplanet` | 51.45 | 58.96 | 58.91 | 58.74 | 57.03 | 53.86 | 51.74 | 51.90 | 51.96 |
| `morph_half` | 52.71 | 58.93 | 58.89 | 58.79 | 57.68 | 55.19 | 53.03 | 51.68 | 51.70 |
| `crop_half` | 56.57 | 60.81 | 60.75 | 60.62 | 59.24 | 56.59 | 57.00 | 54.19 | 54.27 |
| `matrix_601_709`, 601 | 58.21 | 58.97 | 58.93 | 58.87 | 58.18 | 56.53 | 58.46 | 53.32 | 53.73 |
| `matrix_601_709`, 709 | 58.09 | 59.00 | 58.96 | 58.90 | 58.13 | 56.34 | 58.36 | 53.14 | 53.51 |

- **Filtering precision doesn't explain the RX 7600.** A blend of 8, 6
  or 4 bits costs each check at most 1.93 dB against a filter in f64
  (`stereo_tinyplanet` at 4 bits), the wide views little more than the
  rect views, and comes no nearer than 13.46 dB to the RX 7600's
  `fisheye_360`. A 4-bit blend toward zero, the worst tried, costs up to
  5.10 dB and still misses `fisheye_360` by 10.85 dB, while it puts
  `rect_ypr` 2.43 dB under the RX 7600's. Unrounded, the filter's own
  error is 77.8 to 80.4 dB at 8 bits, 71.8 to 75.8 at 6 and 61.5 to
  65.9 at 4; fewer bits never come nearer the reference (asserted).
- **RADV's mip export does.** The mip pass returned each 8-bit level's
  area mean unrounded and left the store to the driver. A 2×2 mean of
  codes is a whole code or a quarter, a half or three quarters past
  one, and an export that packs to f16 toward zero first puts each mean
  on a half code a code low. Each level is made from the one above, so
  it compounds: on the grid, against the reference's of the time, luma
  levels 1 to 4 came out a mean 0.19, 0.52, 0.89 and 1.13 codes low
  (19%, 51%, 78% and 90% of their texels low), and chroma levels 1 to 3
  0.20, 0.48 and 0.74 low. Part of that was the reference's own: it
  took ties up, so its levels ran high, 0.106 to 0.743 codes on luma
  levels 1 to 5 against the chain unrounded, as RADV's export of the
  old means ran as far low (D31). Against the reference as it is now,
  the old means through RADV's export give `fisheye_360` 49.49 dB and
  `fisheye_180` 51.85, not 44.84 and 48.09 (the test prints each
  check). Emulated, this export comes within 0.43 dB of every RX 7600
  number (asserted within 1 dB; the emulation is 0.17 to 0.43 dB the
  higher), in the same order: below a filter in f64, `fisheye_360`
  loses 15.1 dB, `fisheye_180` 10.8, `stereo_tinyplanet` 7.2,
  `morph_half` 5.9, `crop_half` 3.8 and the rect and matrix views 0.4
  to 0.6. With the filter in f64 it gives the same within 0.05 dB.
- **lavapipe, the same way.** With lavapipe's filter (8-bit fractions,
  LOD and blend, each filtered value held to codes, as found above) and
  its export, the emulation came within 0.59 dB of lavapipe's own
  render at every check at be38fa4; on the mips the pass makes now,
  which lavapipe's export stores as they are, it comes within 0.71 dB
  (asserted within 1 dB), which is the check on the method this machine
  allows. The model is of the lavapipe it was
  made on, so it is asserted only where the machine's lavapipe holds
  what it filters from 8-bit planes to whole codes, as the model has it:
  a probe of the checker magnified 2.25 times, read back in linear
  light, finds every pixel within 0.1 of a code here, where the f64
  reference puts 13493 between codes (asserted). With
  `GALLIVM_PERF=no_aos_sampling`, which filters them in floating point,
  13583 are between codes and the model misses by 8.11 dB (5.53 at
  be38fa4), which the test reports and doesn't assert (the branch's
  review found it failed Tier 1 there). At be38fa4 lavapipe's export
  broke fewer of the ties downward (7.7% of luma level 1's texels a
  code below the reference's, against RADV's 19.4%), and alone, with a
  filter in f64, cost `fisheye_360` 8.4 dB (51.55 dB; its luma level 4
  a mean 0.37 codes low).

**The floor on a GPU.** From be38fa4 until the mip pass rounded its
means, `goldens_on_gpu_match_reference` held each CPU check to the lower
of lavapipe's blessed floor and the RX 7600's measurement less 3 dB,
from a table beside the harness (`GPU_CPU_PSNR`): `fisheye_360` at 41.67
dB, `fisheye_180` at 44.77 and `stereo_tinyplanet` at 48.45, on every
GPU, so a loss of up to 4.92 dB there would have passed. The table, its plumbing
and its test (`a_gpu_is_held_to_the_lower_floor`) are gone: a GPU's CPU
checks are held to the manifest's floors, calibrated on lavapipe, as
before be38fa4, and `the_reference_only_path_runs_on_lavapipe` sees
`rect_forward`, blessed at 99 dB, fail that floor itself.

The emulation's numbers argue for no floor of the hardware's own.
RADV's export of what the pass now returns, k / 255, stores k
in every level of every check (asserted), so RADV's filter as emulated
(8-bit fractions, LOD and blend) puts the RX 7600's checks at 58.88 to
60.75 dB, within 0.06 dB of a filter in f64. At be38fa4 the emulation
missed the RX 7600 by up to 0.43 dB, the emulation the higher. The test
takes that missed squared error as RADV's own (its filter, as far as
the model isn't it), adds it to the emulation's now, and predicts each
check; and, as the control, predicts the old means through RADV's
export the same way, against the same reference (dB; the floors as
blessed after the fix):

| Check | RX 7600 at be38fa4 | Emulated now | Missed then, alone | Predicted | lavapipe's floor | Margin | Old means, predicted | Under the prediction |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `rect_forward` | 58.55 | 59.10 | 71.09 | 58.84 | 50.15 | 8.69 | 58.67 | 0.16 |
| `rect_ypr` | 58.04 | 58.90 | 69.36 | 58.53 | 50.24 | 8.29 | 58.28 | 0.25 |
| `fisheye_180` | 47.78 | 58.90 | 59.34 | 56.11 | 48.2 | 7.91 | 51.14 | 4.97 |
| `fisheye_360` | 44.67 | 59.93 | 58.90 | 56.38 | 48.15 | 8.23 | 49.02 | 7.36 |
| `stereo_tinyplanet` | 51.45 | 58.90 | 63.38 | 57.58 | 49.51 | 8.07 | 54.30 | 3.28 |
| `morph_half` | 52.71 | 58.88 | 64.17 | 57.75 | 49.26 | 8.49 | 54.99 | 2.77 |
| `crop_half` | 56.57 | 60.75 | 66.79 | 59.78 | 51.61 | 8.17 | 57.97 | 1.81 |
| `matrix_601_709`, 601 | 58.21 | 58.91 | 70.65 | 58.63 | 50.34 | 8.29 | 58.42 | 0.22 |
| `matrix_601_709`, 709 | 58.09 | 58.95 | 70.26 | 58.64 | 50.18 | 8.46 | 58.35 | 0.29 |

Every prediction clears lavapipe's floor by 7.91 dB or more, asserted
where lavapipe filters 8-bit planes to codes, as the one the goldens
are blessed on does. One that filters them in floating point renders
the wide views within 0.01 dB of a filter in f64 and calibrates
`fisheye_360` at 56.96 dB, which the prediction misses by 0.58 dB; the
test reports that and doesn't assert it (asserted everywhere, the
prediction failed Tier 1 under `GALLIVM_PERF=no_aos_sampling`).

The floors can't tell the fix from the old mips on RADV: against the
reference as it is now, the old means through RADV's export clear every
floor blessed now, `fisheye_360` by 0.87 dB as predicted (49.02 against
48.15; 49.49 emulated alone), so a Tier 2 run that only clears them
says nothing of the mips. The prediction can: with the old means the
views that read level 1 or more come out 1.81 to 7.36 dB under it, and
the rect and matrix views, which barely do, 0.16 to 0.29. So the control
is held to the prediction: the test asserts that `fisheye_180`,
`fisheye_360` and `stereo_tinyplanet`, the views the RX 7600 lost, come
out more than 1 dB under it with the old means, on any lavapipe, since
none of it is lavapipe's; fed the fix's mips in their place, it fails.
Until the review of the mip fix, the control compared the old means
against be38fa4's reference (44.84 dB for `fisheye_360`) with the floors
calibrated against today's, and these docs took that to show the floors
would catch them; they wouldn't. On lavapipe,
`eight_bit_mips_are_the_references_code_for_code` holds the stored mips
to the reference's code for code, so the old pass fails Tier 1 there. A
floor under lavapipe's would make room for a loss the numbers don't
predict: if the RX 7600 comes in under lavapipe's floors, or more than
1 dB under its prediction, the emulation or the fix is wrong about it,
which is a finding for D31, not a floor to lower.

*Measured at 918d031 (odin's fourth run, PR #6,
`hw-reports/odin-918d03171c.md`):* the RX 7600's CPU checks are the
table's "Emulated now" to the hundredth of a dB at all nine (58.88 to
60.75 dB; `fisheye_360` 59.93, `fisheye_180` 58.90), 8.57 to 11.78 dB
above lavapipe's floors and 0.26 to 3.55 dB above the predictions, the
fisheyes the most (2.79 and 3.55 dB). So the squared error the
emulation missed at be38fa4 wasn't RADV's own: it went with the old
mips' stores or the old encode pass, as the limits below allowed, and
RADV filters the stored codes as the emulation's 8-bit model does, or
nearer f64, which these numbers can't tell apart. Its bands are the
emulation's too (next).

**The error by LOD band.** On a GPU each CPU check also measures its
error over the pixels the view shows, in three bands of luma's analytic
LOD before clamping (`reference::lod_map`): below 1, 1 to 2.5, and from
2.5, the ideal comparisons' bound. Each band's pixels, PSNR and share
of the squared error go into the row's note
(`cpu_lod_1_to_2.5_pixels`, `cpu_lod_1_to_2.5_psnr_db`,
`cpu_lod_1_to_2.5_error_share` and so on). On lavapipe, with the mips
rounded, `fisheye_360`'s error is 58% from 1 to 2.5 (50.18 dB over
17098 pixels) and 42% from 2.5 (50.01 dB over 11878), and
`fisheye_180`'s 90% and 10% (51.29 and 50.36 dB); before, 55% and 45%
(48.84 and 48.18 dB) and 88% and 12% (50.23 and 48.06 dB). RADV's
export of the old means, emulated against be38fa4's reference, put
`fisheye_360`'s 48% and 52% there (44.70 and 42.76 dB) and
`fisheye_180`'s 73% and 27% (49.12 and 42.74 dB); of the codes the pass
returns now, 59% and 41% (58.90 and 58.86 dB) and 92% and 8% (58.90 and
58.92 dB), about level across the bands. The rect
and matrix views lie wholly below 1. The emulation test prints every
check's bands. RADV's at 918d031 are those: `fisheye_360` 58.8% and
41.2% (58.90 and 58.86 dB), `fisheye_180` 92.0% and 8.0% (58.90 and
58.92 dB).

Limits: the emulation is of the reference, not of RADV. It shows the
old means through RADV's export reproduce RADV's numbers at be38fa4,
against that reference, not what RADV's filter holds in fixed point,
which the numbers can't tell apart from f64 (0.05 dB). The prediction
takes the squared error the emulation missed then (58.90 to 71.09 dB
alone) as RADV's own and unchanged by the fix; if part of it came from
the mips, the fix removes that too and the prediction is low, as it
was. Until odin's fourth run nothing here had run on a GPU; that run
measured the fix and RADV's bands (above). Whether RADV packs 10-bit exports toward zero too
is unknown (D31); the deep planes' mips return halves, which no pack
moves.

Revisit if: a GPU's CPU check comes in under its floor, or more than 1
dB under its prediction (as the old mips' stores would at five checks
while clearing every floor; the RX 7600 came in at the emulation's own
numbers at 918d031, above the prediction), or a RADV GPU's bands don't
look like the emulation's (even across the bands, near 59 dB).

**The other-driver rule counts the pixels past 4 LSB.**
`goldens_on_host_llvmpipe` on odin's llvmpipe (Mesa 26.2.5, LLVM
22.1.8) failed `fisheye_180` at 5 LSB against the rule's 4, at 62.79 dB
and SSIM 0.99994; the other five stored images came out 3 or 4 LSB off
at 63.13 to 68.31 dB. One pixel's maximum is no tolerance for a newer
LLVM, and the averages alone miss a fault a few dozen pixels wide. The
rule against a stored image at another driver build is now:

- PSNR ≥ 48 dB and SSIM ≥ 0.995, as before;
- at most 4 pixels (C) with a channel more than 4 LSB off;
- no channel more than 8 LSB (H) off.

The count is of pixels: a pixel counts once, by its largest channel
difference, as `diff_stats` and the seam and pole rows count bad
pixels. A fault is a place in the view, and the same fault puts 1.1 to
3 channels past 4 LSB in each pixel by the colours under it (the tiny
planet's implicit LOD 25 channels in 19 pixels, the pole quads 12 in 4,
the seam 572 in 192), so a count of channels would hold a grey line to
a third of what it holds a red one to. `judge` reports both numbers
(the tiny planet's implicit LOD: "PSNR 53.97 dB, SSIM 0.99972, 19
pixels more than 4 LSB off, max 7 LSB"), every run notes
`golden_pixels_past_4_lsb` beside `golden_max_lsb`, so the next run on
odin records LLVM 22's count, and the manifests' thresholds have
`pixels_past_4_lsb_max` and `max_lsb`.
Both manifests were blessed again through `SPHERECUT_UPDATE_GOLDENS=1`
for those thresholds; their commit and date changed with them, and no
floor and no PNG did. Slice 4's `pipeline_goldens` holds its PNGs to
the same rule, through its own `golden_fault`, which
`stored_frames_follow_the_rules_of_section_6` in
`crates/cli/tests/frame.rs` holds to the rule with made numbers, since
lavapipe here always takes the exact branch.

`the_other_driver_rule_catches_local_faults` (Tier 1) makes faults from
each of the six stored views as rendered, which is its stored PNG
wherever `goldens` passes at the build it was blessed on (the test reads
no PNG, since a blessing rewrites them beside it), or renders them
beside it: moved a pixel right or down (a render, or a crop, a pixel
off), the view a pixel wider or narrower at its edges (a fisheye's rim a
pixel off), the seam's pixels, the poles' quads or the pixels within a
pixel of the rim blacked out, and implicit LOD (the seam and pole rows'
control). Measured here, where those renders are the stored PNGs:

| Fault | Views | Pixels past 4 LSB | Max LSB | PSNR | Fails |
|---|---|---:|---:|---:|---|
| moved a pixel right or down | all six | 6018 to 19979 | 137 to 221 | 24.16 to 26.94 dB | all four parts |
| a pixel wider or narrower | all six (`fisheye_360` can't widen) | 7217 to 13466 | 49 to 171 | 26.26 to 31.80 | all four |
| the seam black | `fisheye_180`, `fisheye_360`, `stereo_tinyplanet` | 128 to 192 | 255 | 28.29 to 33.45 | all four |
| the rim black | `fisheye_360` | 604 | 117 | 29.07 | all four |
| implicit LOD, along the seam | `fisheye_360` | 154 | 100 | 45.87 (SSIM 0.99741) | PSNR, the count and the maximum |
| the poles' quads black | `fisheye_180` (8 pixels), `fisheye_360` (4) | 8, 4 | 204, 162 | 41.66, 43.61 | PSNR and the maximum (and the count at 8) |
| the pole's quad black | `stereo_tinyplanet` | 4 | 95 | 53.62 (SSIM 0.99952) | the maximum only |
| implicit LOD, round both poles | `fisheye_180` | 72 | 9 | 53.41 | the count and the maximum |
| implicit LOD, a minified line at the equator | `stereo_tinyplanet` | 19 | 7 | 53.97 | the count only |
| implicit LOD, the equator's row | `morph_half` | 11 | 6 | 55.06 | the count only |
| implicit LOD | `rect_forward`, `rect_ypr` | 0 | 4, 3 | 57.90, 57.48 | nothing: no seam or pole is shown, nothing is far minified |

The test asserts that every fault fails the rule, but implicit LOD in
the rect views, which it asserts stays within 4 LSB; and that exactly
the four faults within PSNR and SSIM are, with which of the count and
the maximum catches each, so a fault that moves into or out of the
averages fails it. The old maximum of 4 caught those four too; the new
rule catches each by the count or the maximum. With C at 20, or H at
100, the test fails.

The drift, against the same PNGs:

- **lavapipe's own options.** `LP_NATIVE_VECTOR_WIDTH=128` and
  `GALLIVM_PERF` set to `nopt`, `brilinear`, `rho_approx` or
  `no_quad_lod`, alone or together, render all six identically.
  `GALLIVM_PERF=no_aos_sampling`, which filters 8-bit textures in
  floating point, puts them 50.50 to 52.56 dB away, SSIM 0.99863 or
  more, with no pixel past 4 LSB and at most 4; `goldens_on_host_llvmpipe`
  passes under it, and so does `pipeline_goldens`' other-driver path
  with its manifest's adapter renamed so that it applies (51.2 dB, at
  most 3 LSB, no pixel past 4).
- **The views a hundredth of a pixel wider or narrower** at their edges
  (asserted to pass): 57.15 to 61.37 dB, 0 or 1 pixel past 4 LSB, at
  most 5 LSB.
- **A sweep of sub-pixel turns and scales** (a probe, not committed):
  wherever PSNR stayed at 56.8 dB or more, an RMS error twice LLVM 22's
  on `fisheye_180`, at most 1 pixel past 4 LSB and at most 5 LSB; at
  about a fiftieth of a pixel, 51.5 to 56.2 dB, 0 to 92 pixels past
  and up to 8 LSB.
- **LLVM 22 on odin:** at most 5 LSB at 62.79 dB (`fisheye_180`), and
  3 or 4 at 63.13 to 68.31 dB on the rest. Its count wasn't recorded:
  at least 1, and by its PSNR (an RMS error of 0.18 LSB) at most 151
  pixels 5 off; the drift made here at 57 dB or more never put more
  than 1 past 4.

So H = 8 is 3 LSB over the 5 of LLVM 22 and of the drift made here, and
under every fault's maximum but the tiny planet's and the morph's
implicit LOD (7 and 6), which the count catches. C = 4 is over the
drift's 1 and under every fault the averages miss, the smallest of them
`morph_half`'s 11 pixels; the faults smaller than that, a pole's quad of
4 pixels, are 95 LSB or more off and fail the maximum. No C and H
separate everything: a fault within 4 pixels and 8 LSB passes, such as
implicit LOD at one pole quad alone, or up to 4 pixels blacked out where
every channel is under 9 codes. In the darkest pixels the fisheyes, the
tiny planet and `rect_ypr` show, the brightest channel is 12, 15 and 52,
so a pixel blacked out there fails. `rect_forward` and `morph_half` have
dark labels: 1666 and 127 of their pixels have no channel over 8, 1170
and 56 of them black already and 171 and 28 with their brightest at 5 to
8, so up to 4 of those blacked out would be 5 to 8 LSB off and pass.

Why: the averages hold the whole image and the count holds a place in
it. The drift made here is a pixel or two near a rounding, at 57 dB or
more (LLVM 22's, at odin's fourth run, none at all); the faults the
averages miss are lines and spots of 4 to 72 pixels, and each is more
than 4 pixels or more than 8 LSB.

Limits: the faults are on the grid, the stored images' only pattern,
made by editing a stored view's render or by this renderer's own debug
mode, not by another driver. C rests on the drift made here and on
LLVM 22's, which odin's fourth run (918d031) noted as no pixel past 4
LSB in any stored image, at most 4 LSB off, at 63.17 to 68.39 dB. A
fault within 4 pixels and 8 LSB passes.

Revisit if: a run notes more than 2 pixels past 4 LSB for another
llvmpipe (LLVM 22 put none there at 918d031), which would leave C less
than twice the drift; or a driver
build that renders the rows right fails the count or the maximum.

*Updated 2026-11-01 (M3.0):* the control rule is no longer the goldens'
alone. `spherecut_testkit::control::must_fail(name, outcome)` is the
rule as a helper, and every M3 suite uses it (M3 plan 4.1 rule 1): a
control that passes fails the test, naming the control, and one that
fails gives back how it failed (a `Result`'s error, a `bool`'s nothing, a
comparison's value), so the caller checks that it failed for the right
reason and by enough. Numbers are compared through `at_most`,
`at_least`, `below` and `above`, where a NaN fails the test rather than
passing for a control that failed. The goldens keep their own run, which
records each control's number in the manifest.

*Updated 2026-11-10 (M3.4):* the metrics gain weighted forms, for the
stitching round trip's masked comparisons (M3 plan 8.1 and 4.2):
`render::compare`'s `psnr_weighted`, `ssim_weighted` and
`diff_stats_weighted` take a `Weights`, one `f64` for each output pixel.
The PSNR's MSE is the weighted sum of the squared errors over three
times the weights' sum. The SSIM is its map's mean with each position of
the window counted by the weight at the window's centre, so an error
within 5 pixels of a mask's edge still counts there.
`diff_stats_weighted` reads the weights as a mask, the pixels above 0.
Weights of 1 give the plain metrics bit for bit. `psnr_weighted` and
`diff_stats_weighted` never read a pixel of weight 0, and
`ssim_weighted` never computes a window whose centre has weight 0; a
pixel of weight 0 under a counted window still counts in the SSIM, a
NaN there included. Weights that aren't of the images' size, that hold a
value below 0 or not finite, or that sum to 0 are refused, so that a
mask that came out empty can't read as a perfect score. The masks come
from `render::seam` (`band_weights` and `lens_coverage`), and an
equirect picture's density from `equirect_coslat`, the cosine of each
row's latitude at its centre, under which a pixel's share of the weights
is its share of the sphere.

Rung 1's floors (D65) are blessed by these rules by the `instrument`
binary, into `crates/render/tests/goldens/instrument.json` beside the
goldens' manifest: written only when every test of the binary passed
and every control failed, and a floor lowered by more than 0.5 dB (an
SSIM floor, by more than 0.0025) only under
`SPHERECUT_UPDATE_GOLDENS=lower`. `goldens` neither reads that file nor
rewrites it (a blessing removes stale PNGs alone), so it stays true
that no Tier 1 test reads what `goldens` rewrites.

*Updated 2026-11-14 (M3.7, D66):* the goldens binary holds a lens
pair's stitch too. `dfish_seam`'s 8 rows (`tests/dfish/seam.rs`) and
`dfish_views`' 9 (`tests/dfish/views.rs`) are plan 10.5's tables, each
list with its own manifest and stored PNGs (two each) under
`goldens/dfish_seam/` and `goldens/dfish_views/`, the rest held by
measured floors, and every control measured and held each run. A pair's
row records its pair's source, so a pair whose calibration, geometry, R
or gains changed fails as changed rather than being compared as a
render (`a_changed_pair_is_not_compared_as_a_render`). A stored row
keeps only the picture of the rig its source builds
(`a_pair_drawn_by_another_rig_isnt_stored`, the M3.7 review's N8), each
row's pictures are held to its blessing on the driver build that
blessed it (`pictures_fnv64`, N6), and blessing one list leaves the
others byte for byte. Rung 2's 5 tests (`tests/dfish/rung2.rs`)
hold rung 1's shots drawn by the shader from rung 1's pairs to rung 1's
pictures by this entry's reference rule; a ledger of their own blesses
their floors into `goldens/rung2.json`, which stores no PNG, as the
instrument blesses its own. A blessing reads `SPHERECUT_UPDATE_GOLDENS`
through `testkit::bless` (F055, D47's note of this date). The goldens'
Tier 2 tests run both lists too: `goldens_on_gpu_match_reference` on
each GPU (RADV on odin) against the rows' CPU and ideal references and
their controls, never lavapipe's stored PNGs, and
`goldens_on_host_llvmpipe` against those PNGs by the other-driver rule;
`rung2_on_radv` holds rung 2 on RADV against lavapipe's pictures by the
other-driver rule, the seam difference with the rule's two LSB
thresholds scaled to the linear light it is held in (D66), and against
rung 1 by the reference rule. The 24 old rows' PNGs and manifest are
untouched. On the cloud's four cores the binary takes 17.54 s, against
9.81 s with M3.7's tests left out (alone, `dfish_seam` takes 3.24 s,
`dfish_views` 3.46 s and rung 2 4.99 s).

*Updated 2026-11-14 (M3.7's last unit):* those times moved with the
slice's fix round and unit (e), which changed the poles' control and
the seam difference's rule on another driver (D66). At aef3e69, on the
same four cores, the binary takes 18.27 to 19.69 s in six runs (18.95 s
on average), against 10.38 to 11.23 s (10.65 s) with M3.7's tests left
out, and 10.90 to 11.47 s with only the three dfish modules left out.
Alone, by libtest's clock in three runs each, `dfish_seam` takes 3.66
to 3.93 s, `dfish_views` 3.67 to 3.86 s, and rung 2's module 5.57 to
5.64 s, its five renders now beside four tests of its rule and its
ledger.

## D33. View conventions

*2026-10-30, M1 slice 7. The M1 plan's D31 (section 7.4), as built:
`sphere::orient` has held the convention since slice 3a, and slice 7
adds the drag, the zoom and the projection switch on it, in
`sphere::grab` and the app's `view` module.*

What:

- **Orientation.** yaw > 0 turns right (from −Z toward +X), pitch > 0
  looks up, and roll > 0 rolls the camera clockwise as the viewer sees
  it, so the horizon turns counter-clockwise: q = R_y(−yaw) · R_x(pitch)
  · R_z(−roll), and world = q · view. At |pitch| = 90°, `to_ypr` puts all
  the heading into yaw. The GUI, `frame`'s flags, M2's keyframes and the
  MCP tools all use it.
- **The drag** (`grab::start`, `solve_level`, `solve_free`). A press
  records the world direction under the pointer and the roll. Dragging
  keeps the roll and solves for the pitch and yaw that put that
  direction under the pointer: the pitch root nearest the current pitch,
  clamped to ±90°. Near a pole, where no orientation with that roll
  reaches it, the closest one is taken and the fit is `Clamped`. With
  Ctrl the drag is free: the smallest rotation, which may roll.
- **Zoom keeps the direction under the pointer** (`grab::zoom_about`).
  Scrolling divides hfov by exp(0.0015 · points scrolled). egui's
  `zoom_delta` (Ctrl+scroll, a touchscreen pinch) divides it by the
  delta. + and − step by 1.15 about the view's centre. hfov stays
  between 10° and the projection's maximum. Zoom input is dropped while
  a switch is under way, which sets the field of view itself.
- **Pointer to lens point.** The pointer's points times the pixels per
  point, less the viewer's origin in whole pixels, go through
  `sphere::pixel::to_lens` at pixel centres, over the same rect the paint
  callback draws into (D36). The point under the pointer is the pixel the
  shader drew there, at any scale.
- **The presets** (Rect, Fisheye and Tiny planet; buttons and keys 1, 2
  and 3) morph the lens over 250 ms with smoothstep, and slerp the
  orientation with it. Rectilinear eases to 170° at most, and fisheye to
  180° at least. Tiny planet is stereographic 300° looking straight down
  (pitch −90°, roll 0), and leaving it levels the view. A drag cancels a
  switch under way. A switch started during another starts from the
  nearer of the two projections the lens is blending, so the picture
  jumps once: a lens blends two projections, not three. The View menu's
  slider sets the morph directly.
- **Metadata.** sv3d crop bounds are applied (D31). An sv3d pose is read
  and shown in a notice, not applied. A stereo source shows its left
  eye.

Why: one convention serves the UI, `frame`, M2's keyframes and the MCP
tools. A level horizon is what people expect when they drag 360° video.
Mapping the pointer in physical pixels, with the callback's own rounding,
makes "the point under the cursor stays under it" exact at fractional
scales. Without the crop, padded or partial equirects would be
misprojected. The Spherical Video V2 wording leaves the pose's direction
ambiguous, so applying it waits for a tagged file checked against
YouTube in M2.

Tested:

- `sphere::grab`'s proptests, 10 000 cases by default and 100 000 in
  the slice's check, over random orientations, projections, morphs,
  fields of view and points. An `Exact` fit puts the direction within
  1e-9 rad of the pointer's and its lens point within 1e-6. A `Clamped`
  fit has no closer pitch on a 0.01° grid around it. The roll is kept to
  1e-9, at pitches more than 1e-4 rad from a pole (at the pole
  `Ypr::from_quat` folds the roll into the yaw). `zoom_about` keeps the
  direction under the point.
- kittest on lavapipe (`crates/app/tests/viewer.rs`):
  - the marker drag at 1 and 1.25 pixels a point: press on the red F
    marker's centroid, drag 30 by 18 points in 6 moves and let go. The
    centroid in the rendered image lands 0.09 and 0.34 px from the
    release point (the limit is 0.5), and the app's q equals
    `solve_level`'s to 1e-9;
  - zoom by the wheel and by `zoom_delta` keeps the direction under the
    pointer within 1e-9;
  - the switch takes 15 frames at 60 Hz, and ends on the preset's lens
    alone.
- The drag test looks through the fisheye. An equidistant lens moves a
  disc's image nearly rigidly, but rectilinear's stretch away from the
  centre moved the 8° disc's centroid 0.7 px off the grabbed point over
  the same drag, though the grabbed point itself lands exactly.

Revisit if: M2's keyframes need a convention for roll at the poles that
`to_ypr` doesn't give, or a tagged sv3d pose file arrives.

*Updated 2026-11-01 (M3.3):* the rig frame, Spherecut's world at zero
stabilisation (M3 plan 6.2), is this convention's frame: +X right, +Y
up, and the front lens looks along −Z. A lens's own frame is Mei's and
OpenCV's: +x right, +y down, +z along its axis. F = diag(1, −1, −1), a
half turn about x and so a rotation, never a reflection, carries a view
frame looking along −Z into a lens frame. Each lens's
lens_from_rig = E_b · F · Q_tuneᵀ · T_b · S, where Q_tune is the tune's
yaw, pitch and roll read by `Ypr` as above, so a positive tune yaw turns
the lens right as seen through it. `sphere::rig` defines the frame, and
`sphere::fisheye::F` is F. Block 1's centre
c_1 = lens_from_rig_0⁻¹ · (sign(tz) · t_1) turns with lens 0's rotation,
its tune included, as the stored t_1 is in lens 0's frame. Under fitted
extrinsics both E_b are the identity, block 1's view frame is
F⁻¹ · relative · F · S, lens 0's carried by the measured rotation, in
place of a half turn about the turn axis, and c_1 takes the measured
translation as it stands, with no sign(tz), since it is already lens
1's centre in lens 0's frame: untuned,
lens_from_rig_1 = relative · lens_from_rig_0, and block 1's tune turns
it in its own view frame whichever way the relative rotation turns it
over. `synth::lens::compose` writes the same composition from the
plan's text with its own code, at the default tune and under stored
extrinsics, and `crates/synth/tests/lens_against_sphere.rs` holds the
two within 1e-12 rad on every value of the small enums. The rest is
checked by hand in `crates/sphere/tests/rig.rs`: where the tune sits
(`rig_tune_turns_each_lens_as_seen`), c_1's turn with lens 0's tune
(`rig_centre_turns_with_lens_0s_tune`), and the fitted composition at
half turns about X and Y under either turn axis
(`rig_fitted_extrinsics_compose_by_hand`).

*Updated 2026-11-28 (M3.6's first commit, F021):* the sign(tz) above is
now a reading of the stored translation (`TranslationConv`, D68's note
of this date): as stored, c_1 = lens_from_rig_0⁻¹ · t_1 as above, or
the camera centre, c_1 = −lens_from_rig_1⁻¹ · t_1, which turns with
lens 1's rotation, its tune included. No value negates t_1.

## D34. The playback engine

*2026-10-28, M1 slice 5. The M1 plan's D32 (section 8), adjusted to
what was built. Slice 5 lands it in parts. The first part is the
clocks, the UI thread's guard, the frame cache, its budget and the
numbers the overlay reads. The second is the engine: the `Player`, the
decode workers with catch-up, the upload thread and its GPU slots, the
presenter, shutdown, and the seam that slice 6's audio fills. The third
is the Tier 2 benchmarks that play through it on hardware, in H1; what
hw-test does for them is D37's.*

What:

- **Clocks** (`core::clock`). A `Clock` gives the media time at an
  `Instant` (`time_at`). The engine starts, stops and sets it (`play`,
  `pause`, `set`) at the instant that happens. Every method returns at
  once, from any thread.
  - `SystemClock` (paused at 0, or `SystemClock::at(time)`) keeps an
    anchor: an exact time, the instant it was shown at, and whether it
    runs. While it runs it adds the monotonic nanoseconds since the
    anchor as an exact fraction of a second, rounded to a nanosecond
    only where the exact sum doesn't fit `Time`'s `i64` rational. An
    instant before the anchor shows the anchor.
  - `ManualClock::new(frame)` ignores instants. It moves only by
    `advance(by)` or `step(frames)`, and only while it runs, so a test
    or M2's export steps it frame by frame. A sum past what a `Time`
    holds leaves it where it was.
  - Both keep their state in a sequence lock made of atomics, in safe
    Rust. A writer takes it with a compare-and-swap, and a reader
    retries while a write is under way. The UI thread reads the clock
    every frame, and never waits on a mutex.
- **The UI thread's guard** (`core::blocking`).
  - `mark_ui_thread()` marks the calling thread with this build's
    policy, `OnBlock::for_this_build()`. That is `Panic` with debug
    assertions (debug builds and `cargo test`), and `Log` in release,
    which counts every call (`blocked_on_ui_thread`) and logs the first
    with `tracing::error!`.
  - Test harnesses call `mark_ui_thread_with(OnBlock::Panic)`, so that
    a test built in release mode panics too.
  - `may_block(what)` is `#[track_caller]`. On a marked thread it
    panics with "<what> would block the UI thread (at file:line:col)",
    or logs that. On any other thread it costs one thread-local read.
    Playback's lock wrappers (the status lock, the cache's and a
    slot's) and the public methods that lock through them are
    `#[track_caller]` too, so the line named is the caller's, which a
    release build's log needs to say which UI path blocked.
  - It is called, so far, from these blocking helpers:
    - core's `fs`: reading links and metadata, creating and persisting
      a file;
    - media: opening and probing a file, opening a hardware device and
      a Vulkan decoding device, seeking and decoding (`FfmpegVideo`,
      `VideoDecoder`), reading MP4 boxes and the trailer's magic,
      `inject`, `Mp4Writer`'s create, pushes and finish, the Matroska
      remux, doctor and its distro check, and the render node lookup in
      sysfs;
    - render: `Gpu::headless`, and the banded readback, which holds the
      `Device::poll` with a wait and the `recv` of the map's result;
    - synth: the synthetic decode, and the gated backend's wait;
    - playback: the frame cache's lock and its waits, reading the
      memory available, the player's status lock and the other locks
      its threads share, a GPU slot's lock, a decode worker's wait for a
      request (the channel `recv` of plan section 8.6), the upload
      thread's wait for the GPU at shutdown, and `Player::join`.
  - The `Player`'s UI side uses only `try_lock`, `try_recv`,
    `try_borrow` and atomics, so it calls none of them.
- **The frame cache** (`playback::FrameCache`):
  - **Contents.** It holds `Arc<VideoFrame>`s, which it shares with the
    upload thread, so no plane is copied. They are keyed by (stream,
    clip time) in a `BTreeMap`. Bytes are counted from each frame's
    `VideoFrame::bytes()`, its buffers' real sizes, padding included.
  - **Runs.** Frames are linked by (stream, run, place), from D29's
    numbering, so the frame after or before a held one is known without
    a decode (`next_after`, `prev_before`, `following`, `run_end`).
    `frame_at(at)` answers only when the frame linked after the latest
    one at or before `at` is later than `at`, since only then can no
    undecoded frame lie between.
    - A frame offered at a time already held, from another run, is
      `Known`: the held frame stays, and the new run links to it too.
    - Two frames of one run at one time (a broken mux whose timestamps
      tie) keep the later one, and the run's links pass over the tie.
    - A (run, place) that comes again at another time is a decoder that
      numbered its runs afresh: the old link goes, so no false link is
      made. `forget_runs(stream)` drops a stream's links when a new
      decoder opens on it.
    - An evicted frame takes only its own links with it. The links
      between the frames that are left stay.
  - **Policy.** The playhead (`set_playhead`, or `try_set_playhead` on
    the UI thread) splits each stream's frames into four groups:
    1. the *current* frame, the latest at or before the playhead;
    2. the frames *behind* it;
    3. the *window*: the frames after the playhead, nearest first, as
       long as they are within `ahead` (the decode-ahead target, which
       the plan's `PlayerConfig` sets to 1 s) of the playhead and their
       bytes are within
       the budget's half split evenly between the streams offered
       frames since the last `clear`. The nearest frame ahead is always
       in the window;
    4. frames ahead past the window.
    - The current frame and the window are never evicted.
    - Over budget, the frame farthest behind its stream's current frame
      goes first, across all streams. Only when no stream has a frame
      behind does the frame farthest past its stream's window go.
  - **Back-pressure.**
    - A frame ahead goes in only if it would be in the window.
      `insert` waits on the cache's `Condvar` until it would be (the
      playhead moves, the budget grows), until its `StopToken` stops,
      or until `close()` is called. It wakes every 20 ms to look at the
      token, and returns `Stopped` when that stops.
    - `try_insert` returns `Full` instead of waiting.
    - `wake()` wakes the waiters after a seek has stopped their tokens.
    - A frame at or behind the playhead never waits, since playback
      waits for it. It is `Dropped` when evicting every frame farther
      behind still leaves no room.
    - `wait_for_change(seen, timeout)` waits for the cache's
      `generation` to move, for the upload thread.
  - **Pins.** `pin(stream, frame, stop)` puts the frame a request
    landed on in, past the window if it must be, and keeps it from
    eviction until `unpin` (the upload thread's, once the request is no
    longer the target: the presenter has put every stream's landing up,
    or a newer request has come), the stream pins another, or `clear`. Every landing goes in
    that way. Without it a keyframe seek back with the cache full lost
    its keyframe to the frames decoded on from it (after a seek back
    all the history is ahead, so the keyframe is the frame farthest
    behind), and the presenter waited for it for good. A pinned frame
    may hold the cache past its budget, by a frame a stream at most.
  - **Frames alive.** The budget counts the frames the cache holds.
    The frame a worker decoded and waits to insert, and frames evicted
    while the upload thread or a worker still holds them, are alive
    beside them, about a frame a stream more: in the 256 MiB 5.7K run
    below, 261 MiB of frames were alive at worst with 237 MiB held, and
    with the X5's two 8K streams it is about 88 MB. Auto's quarter of
    the memory available leaves room for it.
  - **Too small.** Eviction stops when only current frames and windows
    are left, even past the budget, so a budget too small for a
    stream's current frame and the nearest one ahead still holds both,
    and playback goes on. `CacheStats::too_small` (the "frame cache
    too small" notice) is set while the budget is under `MIN_FRAMES`
    (6) frames: 6 × the sum, over the streams, of the bytes of each
    stream's last frame offered.
  - **The UI thread** uses only `try_set_playhead` and `try_stats`,
    which never wait for the lock and say when it was taken. Every
    other method calls `may_block` before it locks, naming its caller.
- **The budget** (`playback::budget`):
  - `auto_budget(meminfo, cgroup_max, cgroup_current, cgroup_stat)` is
    pure, over the files' text: clamp(¼ × `MemAvailable`, 512 MiB,
    8 GiB), then capped at ½ × (`memory.max` − the working set). The
    working set is `memory.current` less `memory.stat`'s
    `inactive_file`, the page cache the kernel reclaims before it holds
    a cgroup at its limit, as Kubernetes counts it. A container reading
    a large file sits near `memory.max` on page cache alone: 4 GiB with
    4.29e9 bytes current left a budget of about 2 MiB before.
    - `memory.max` reading `max` is no limit.
    - Text that can't be read says nothing: no `MemAvailable` (or one
      not in kB, or not a number) leaves the 512 MiB floor, and a
      `memory.max` that isn't a number is no cap. A `memory.current`
      that can't be read counts as 0, and a `memory.stat` without a
      readable `inactive_file` as no page cache.
    - The cap applies after the clamp, so it can go below the floor,
      and to 0 when `memory.current` is past `memory.max`. The cache
      then holds only the minimum the "too small" rule keeps.
  - `read_auto_budget()` reads `/proc/meminfo`, the `0::` line of
    `/proc/self/cgroup`, and `memory.max`, `memory.current` and
    `memory.stat` of that cgroup and each of its ancestors under
    `/sys/fs/cgroup`, up to the
    mount's root. The tightest room counts, since every ancestor's
    limit applies (a Flatpak's limit can sit on its parent's slice). In
    a container with its own cgroup namespace (Docker and Podman on
    cgroup v2) `/proc/self/cgroup` reads `0::/`, and the container's
    limit is the root's; the host's root has no `memory.max`.
  - `CacheBudget` is `Auto` (the default) or `Bytes(n)`.
    `CacheBudget::parse_mib` reads `--cache-mb`'s and
    `SPHERECUT_FRAME_CACHE_MIB`'s values: `auto`, or a whole number of
    MiB above 0. `CacheBudget::choose` takes the flag first, then the
    environment, then Settings. An environment value that can't be read
    is passed over and returned (`env_error`) for the caller to warn
    about.
  - `budget::recheck(configured, now, held)` is what the upload
    thread's 5-second recheck sets: what `configured` stands for, with
    the `held` bytes the cache holds counted back into `MemAvailable`
    and into the cgroup's room, since both readings count them as used.
    Without that, Auto shrank at each recheck as the cache filled, and
    evicted as it went: odin's 6 GiB settled near 4.8 GiB, and a 4 GiB
    container's 1.5 GiB at 1 GiB.
    - **Under pressure** it gives memory back. What the cache and the
      rest have together is `MemAvailable` with the cache's bytes, or
      the cgroup's room with them where that is tighter (in a
      container `MemAvailable` is the host's). The cache holds no more
      than leaves 1 GiB of that free, and no less than ¼ of it, below
      the floor and below an explicit size too; `set_budget` evicts
      behind frames first.
    - What the two have together doesn't change as the cache evicts,
      so each recheck sets what the one before did. The first rule, ¼
      of it once less than 1 GiB was available, swung: with 1.4 GiB
      available before playback Auto went 512, 358, 512, 358 MiB every
      5 s, evicting about 150 MiB each time (the re-review's finding).
      Now it holds 410 MiB. A set 30 GiB with 24 GiB available holds
      23 GiB, where the first rule let the cache fill memory and then
      cut it to a quarter.
- **`PerfStats`** (`playback::perf`), the one source of the overlay's,
  the smoke run's and the benchmarks' numbers (plan section 10):
  - stages (`Decode`, `Download`, `Convert`, `UploadCpu`, `UploadGpu`,
    `RenderCpu`, `RenderGpu`, `UiFrame`, `ShownInterval`, `AvOffset`)
    keep their last 256 samples in milliseconds;
  - counters (`FramesDecoded`, `FramesUploaded`, `FramesShown`,
    `Dropped`, `DecodeDropped`, `Hitches`, `Seeks`, `SeeksSuperseded`,
    `CacheWaits`, `AudioUnderruns`) are `AtomicU64`s;
  - `summary` gives the count recorded, the last sample, the mean, p50,
    p95 and p99 by the nearest rank, and the maximum. `snapshot` gives
    every stage's summary and every count.
- **Threads** (plan section 8.1). Each is named, and its `JoinHandle`
  goes on a channel that `join` reads, so the threads a thread starts
  are joined too:
  - the UI thread, the caller's, which sends commands on unbounded
    channels and reads with `try_lock`, `try_recv` and atomics;
  - `upload`, started by `Player::new`;
  - `open`, one per open, which ends once it has started the workers;
  - `decode-v{i}`, one per video stream opened.
- **Opening** (`Player::open`, or `open_streams` for several video
  streams). Every open bumps the player's epoch and queues an exact seek
  to 0 on each stream's channel, so the first frame comes as any seek's
  does. The open worker then:
  1. picks each stream's decoder (below);
  2. opens the file's audio through the seam (below), with a token that
     a newer open or shutdown stops;
  3. under a lock that keeps opens in order, and only if no newer open
     has started, clears what the file before left in the cache and the
     slots, resets the status, and starts the workers.
  - Each worker opens its own decoder, with the player's shutdown flag
    as its interrupt, so `begin_shutdown` ends a blocking read.
  - A worker of a file closed since writes no status and sends no
    event, and its frames can't reach the next file's cache:
    `FrameCache::try_insert_until` checks the open's token under the
    cache's lock.
- **The decoder** (`playback::decoder`, amendment 9).
  `DecoderPreference` is `Auto` (the default), `Software` or
  `Only(kind)`. `Only` fails rather than fall back, as `frame --decoder
  vaapi` does.
  - Under `Auto`, `doctor::check_format` maps the stream's codec, depth
    and chroma to the doctor check that covers it: H.264 High, HEVC
    Main, HEVC Main 10 or AV1 Main, all 4:2:0. The kinds whose check of
    it works then decide:
    - none: software, saying why;
    - one: that kind;
    - both: Vulkan Video on a discrete GPU, where VA-API's copy out of
      video memory was the slower on odin, and VA-API otherwise.
  - Hardware falls back to software (`Fallback::Software`). A format no
    check covers, or a file probe can't read, decodes in software.
  - The checks come from `PlayerParts::hw` (the GUI's startup doctor).
    Otherwise the first open that needs them runs them, on its worker,
    and the player keeps them. They run on the GPU's render node
    (`media::hw::render_node` from the adapter's PCI ids), or on
    `PlayerParts::render_node`.
  - The choice and why go in `StreamStatus::choice`. A decoder's
    `FellBack` event goes in `StreamStatus::fallback` and `decode`, and
    out as `PlayerEvent::FellBack`.
- **Decode workers** (plan sections 8.3 and 8.4):
  - **Requests**, one at a time, the latest winning. The UI stops the
    requests before with `StopSource::next()`, then sends, so a seek or
    a wait for room that the next request makes pointless stops at its
    next frame. `StreamStatus::seeks` counts the requests started,
    superseded, decoded and answered from the cache.
  - **A seek** moves the cache's playhead to `at` first, so the frame it
    lands on never waits for room.
    - If a run in the cache holds the frame shown at `at` (`frame_at`),
      that frame answers it, and decoding goes on from the end of the
      run. The decoder is sought to the run's last frame, unless it is
      there already.
    - Otherwise the decoder seeks, and its frame starts a new run.
    - The landing (`StreamStatus::landed`: the request, the time, the
      pts and the `Exactness`) is what the presenter waits for.
  - **A step** follows `next_after` and `prev_before`. Past the links, a
    step forward decodes on from the frame there, and a step back seeks
    to a tick before it.
  - **Decoding ahead**, between requests: frame after frame into the
    cache, with the latest request's token, through the cache's
    back-pressure wait. A frame whose wait a request stopped is kept,
    and offered again when decoding resumes from it.
  - **Catch-up.** While the clock runs and the newest frame decoded is
    more than two frame durations (its own, else the stream's rate)
    behind the clock, the worker calls `catch_up(Some(clock))`. The
    frames passed over count as `DecodeDropped`, by run places, else by
    the time between over the duration. Once a frame at or after that
    time is out, it calls `catch_up(None)`.
  - **End and failure.** At the end the worker sends `StreamEnded` and
    sets the stream's end time. A failure sets the stream's error and
    the request it failed, so the presenter doesn't wait for it, and
    sends `DecodeFailed`. A frame decoded after it (a seek past it)
    clears it.
  - `Decode`, `Download`, `Convert` and `FramesDecoded` come from the
    decoder's own numbers.
- **GPU slots** (`playback::SlotRing`): six slots, of which `gpu_slots`
  (3 to 6, default 4) are used.
  - **State.** A slot's state is one `AtomicU64`: Free, Writing, Ready,
    Shown or Dead, plus a version that every claim bumps.
    - Its frame's fields (stream, epoch, time, pts, run, place,
      duration) are atomics written while it is Writing. They are read
      without a lock, and a read counts only when the word is the same
      before and after it.
    - Its `Arc<GpuFrame>` is in a `Mutex` that the UI thread only
      `try_lock`s.
  - **Claims.** The upload thread claims only a Free slot whose
    `Arc<GpuFrame>` the ring alone holds (strong count 1), so no paint
    callback that sampled it can still be unsubmitted. A slot freed
    while a callback holds it waits, Free, until the callback lets go.
  - **Showing.** The presenter shows a Ready slot by compare-and-swap
    against the word it read (`try_show`). It gives the slot back as
    Ready (`unshow`) when it shows another, so a frame shown before can
    be shown again.
  - **Reuse.** A slot's `GpuFrame` is made for the first frame of its
    shape and reused for every frame of that shape.
  - **Out of memory** (risk 11). A slot the GPU has no memory for is
    Dead for good: the player sends `SlotDropped`, and playback goes on
    with one fewer. That holds while more slots live than streams play:
    two streams need three, since each stream's frame on screen stays
    Shown until its next is up. With as many live slots as streams, or
    fewer, every live slot is Shown and a seek or a step never lands
    (the re-review found two Dead of four stalling two streams). Slots
    die only when the GPU is out of memory, so the viewer (slice 7) is
    to treat a `SlotDropped` that leaves no more live slots than
    streams as a GPU failure.
  - Slots past a smaller setting give their memory back once they are
    Free and unheld.
- **The upload thread** (plan section 8.3):
  - It builds the `Uploader` (the ingest pipelines) and reads the
    budget on its own thread, so `Player::new` waits for neither.
  - **What it uploads**, per stream, as far as its share of the active
    slots (at least 2):
    - while a seek or a step is on its way, nothing until it lands, then
      the frame it landed on. Until every stream's landing is in a slot
      the share is one, so a stream that lands late still finds a slot
      Free; a stream that failed the request, or never opened, is left
      out of the wait. Its landing is unpinned once the request is no
      longer the target, not once it is in a slot: with too few slots the
      presenter shows each stream's as it comes, and a landing gone from
      the cache left its stream wanting nothing, keeping its old frame's
      slot from the stream still waiting (the re-review's finding);
    - otherwise, the frame at the playhead. With fewer than two active
      slots a stream, while any stream's frame at the playhead isn't in
      a slot, the share is one too: on three slots one lens's next frame
      took the last free slot while the other's frame at the playhead
      was still decoding, and with the clock waiting nothing freed it,
      so the lenses showed different frames (found by the re-review's
      fixes' tests: [1, 0] while playing, every run, with the second
      decoder 150 ms a frame);
    - while playing, the frames after it, in order, as far as they
      follow on: linked to the one before, or of another run but
      starting where it ends (decoding goes on from the end of a run
      the cache held in a run of its own). *Updated 2026-10-30 by H1:*
      it took the next frame by time, so after a seek back (each loop
      of odin's real-time benchmark) the frames the cache held from
      before it, ahead of the new playhead past a gap, filled the slots
      while the decoder brought the frames after the seek's one by one;
    - while paused, the next frame, then the one before (by the run
      links), then more frames after.
  - **How.** It uploads one frame per pass, the streams taking turns by
    rank.
    - It frees the Ready slots no longer wanted: another open's, a run
      a seek left, frames passed. A Shown slot is never freed, so the
      frame on screen stays up until the next is Ready.
    - With nothing to do, it waits for the cache to change, 20 ms at
      most.
  - **Uploads** use `upload_placed` with the stream's placement (the
    crop, and the shown eye of a stereo layout), as `spherecut frame`
    does. Each records `UploadCpu`, `UploadGpu` and `FramesUploaded`,
    then asks for a repaint.
  - **Errors.**
    - Out of memory, making or writing a slot, kills that slot.
    - A lost device sets `gpu_error`, sends `GpuFailed` and stops
      uploads.
    - Any other error sends `UploadFailed`, and that frame isn't tried
      again.
  - **Timers.**
    - Every 250 ms it reads the cache's numbers, for `CacheWaits` and
      the "too small" notice (`CacheTooSmall`, once an open).
    - Every 5 s (`BUDGET_RECHECK`) it reads the memory available
      (`read_auto_budget`) and the cache's bytes, and sets what
      `budget::recheck` gives: what the setting stands for, and with
      under 1 GiB available no more than a quarter of it, below an
      explicit size too.
  - At shutdown it waits for the GPU at most 1 s
    (`Gpu::wait_for_submitted_until`, D56), then closes the cache,
    which ends every wait in it.
- **The presenter** (`Player::present(now)`), once a UI frame:
  - **The time.** It picks for `clock.time_at(now + latency)`, plus
    `av_offset` while the clock runs: a positive offset shows the frame
    due that much later, video ahead of the audio. Paused, the frame at
    the clock's time shows, so a frame-exact seek or step keeps its
    frame whatever the offset. The latency is the median of the last 32
    UI frame intervals, at most 50 ms.
  - **After a seek or a step** it keeps the frames on screen until
    every stream has landed the request (or failed it) and the frame
    landed on is in a slot. Then it shows them together and sets the
    clock:
    - to the frame's time after a step, a landing after `at`,
      `AfterLast`, `Truncated` or `KeyframeOnly`;
    - to `at` otherwise.
    - Playback, if wanted, starts once each stream has the frames
      after its own Ready too, following on from it: `PREROLL_FRAMES`
      (2), or one fewer than its share of the slots, or as many as
      reach its end; and once the audio is `ready` for
      `PREROLL_AUDIO`. After `PREROLL_LIMIT` (2 s) it starts anyway.
      The state is Seeking until it does. *Updated 2026-10-30 by H1:*
      it started with the seek's frame alone, so a decoder only just
      ahead of real time after a seek (Vulkan Video at 5.7K, bringing
      the frames after a loop's seek every 17 to 33 ms) had each next
      frame come late, and the presenter passed over 4 to 9 at each of
      odin's loop points.
    - Showing every stream's new frame together while the old ones stay
      up takes two slots a stream. With fewer live (three slots for two
      streams, or four with one Dead), each stream's new frame goes up
      as soon as it is Ready, which gives its old slot back for the next
      stream's, and the clock is set once every stream's is up. Without
      that, and the upload thread's share of one while it waits, two
      streams on three slots deadlocked on every seek.
  - **Otherwise** each stream shows the Ready slot with the latest time
    at or before the clock's, which suits variable frame rates.
  - **Counts.**
    - It records `UiFrame` and `Hitches`: an interval over 1.5 × the
      median of the last 32, not of the latency, whose 50 ms cap made
      every frame of a steady UI under 20 fps a hitch.
    - It counts `FramesShown`, and `Dropped`: the frames passed over
      while the clock runs, by run places, else by the time between
      over the duration.
    - It records `ShownInterval` and `AvOffset`.
  - **The playhead.** It moves the cache's playhead
    (`try_set_playhead`) to the clock's time, or to a seek's `at` while
    the seek is on its way. During a step, the worker moves it. When
    the cache's lock is taken, the next `present` tries again, and a
    repaint is asked for so that one comes: until then the upload
    thread picks frames around the old playhead. Whatever drives the
    player presents while it waits on it, as the GUI does every frame
    and the benchmarks do.
  - **The end.** Once the clock passes the first stream's end (its last
    frame's end, else its duration), it pauses on the last frame and
    sends `Ended`. `play` then starts from 0. *Amended 2026-10-31:* the
    clock stops at the last frame's time, not the time of the frame on
    screen, so a last frame uploaded too late for its time comes up
    once it is (on lavapipe under load the clip ended on an earlier
    frame). Before decoding reached the end (its duration), the clock
    stops a frame's length before it, as the frame on screen lasts.
  - **Instant steps.** A step of one frame either way is instant when
    the frame next in the run is in a Ready slot, which the upload
    thread sees to while paused. It is shown at once, the clock moves
    there, and no request goes out; so a second step before the next
    present (two key events in one UI frame) goes on from it.
  - **Steps on their way.** A step made while a seek or a step is on
    its way goes on from where that lands: its frames add to a step's,
    from the frames that step started from, and a seek's frame is the
    one it starts from, found as the seek finds it. For a keyframe seek
    that is its keyframe, or the frame shown at its time when the cache
    holds it, since the seek lands there then; the step carries the
    mode on (`Want::Step { mode }`), and so do the steps after it.
    Before, a step started from the frame still on screen and
    superseded the request, so a seek then a step lost the seek; and
    until the re-review a step during a keyframe seek started from the
    time asked, so `seek(45, Keyframe)` then `step(1)` showed 46 where
    the seek alone shows 40.
  - **A step's playhead.** The presenter leaves a step's playhead to the
    worker, which sets it to where the step starts, as a seek's worker
    does, and then frame by frame. It once moved it only frame by frame:
    when the seek's playhead had missed the cache's lock and a step
    superseded the seek before its worker started it, the playhead
    stayed behind, and the frames the step decoded on from a keyframe
    far past it waited for room for good.
- **The `Player`** (`playback::player`), driven from one thread:
  - **Making one.** `Player::new(PlayerParts, PlayerConfig) ->
    Result<Player, PlayerError>`.
    - `PlayerParts { backend, gpu, clock, audio, repaint, hw,
      render_node }`, with `PlayerParts::new(backend, gpu, clock)`
      leaving the rest out.
    - `PlayerConfig { cache, ahead, gpu_slots, decoder, av_offset_ms }`.
  - **Commands**, which return at once: `open`, `open_streams`, `play`,
    `pause`, `seek(at, SeekMode)`, `step(frames)` and `set_config`.
    `set_config` changes the budget and the window at once (on the
    upload thread), the slot count as slots come free, the decoder at
    the next open, and the offset at the next frame.
  - **Reads**, which never wait:
    - `present(now) -> Option<Presented>`: each stream's `ShownFrame`
      (its slot, its frame and its `Arc<GpuFrame>`), whether a frame
      changed, and the time picked;
    - `snapshot() -> PlayerSnapshot`: the state, path, epoch and clock;
      whether it plays, and whether that is wanted; whether it is at
      the end; the frames shown; each stream's status; the audio, the
      cache, the budget, the slots, the counters and the GPU error; and
      whether the threads' part is fresh;
    - `events()`, which is `try_recv` until empty;
    - `config()`;
    - `slots()`, `cache()` and `perf()`, which the viewer and the
      benchmarks read.
  - `PlayState` is Empty, Opening, Seeking, Paused, Playing or Failed
    (every stream failed).
  - Errors are `PlayerError { code, message }`, which carries D27's codes
    from media and render errors.
- **Shutdown** (plan section 8.5):
  - `begin_shutdown`, which `Drop` calls too, returns at once. It sets
    the flag and shuts down both stop sources: the requests' one, whose
    flag is FFmpeg's interrupt, and the opens' one. It sends each worker
    `Close`, pauses the clock and wakes the cache's waiters.
  - `join(budget)` calls it, then polls the threads' handles every 2 ms
    until every thread has ended or the budget is spent. It returns
    `ShutdownReport { joined, panicked, still_running, took }`. Threads
    still running are left detached, and logged.
- **The audio seam** (`playback::audio`), for slice 6:
  - An `AudioOutputFactory` in the parts opens a file's audio on the
    open worker, or says it has none (`Ok(None)`).
  - Its `AudioOutput` gives the clock that video follows from then on
    (its `set` is the audio's seek), and `ready(ahead)` for the
    preroll.
  - Without one, video plays on the parts' clock.
- **The Tier 2 benchmarks** (`crates/playback/tests/tier2_playback.rs`,
  plan sections 12.2 and 12.3, risk 1). Each plays a file through a
  `Player` on the machine's GPU, as the GUI will:
  - `present` and `snapshot` at 60 Hz deadlines, on a thread marked with
    `OnBlock::Panic`, so that any wait there fails the benchmark on the
    hardware too;
  - each new frame projected (rectilinear, 90°, anisotropic) into an
    offscreen 1920×1080 target and encoded into an `Rgba8Unorm`
    texture, recording `RenderCpu` and the GPU's `RenderGpu`. The raw
    view's two lenses go side by side, 960×1080 each, through the same
    projection, since the GUI's raw view comes in slice 7.
  - The decoders open on the rendering GPU's render node (or
    `SPHERECUT_RENDER_NODE`'s), where doctor's checks run once per
    benchmark and are handed to each player.
  - A run is two passes, each on a player of its own. **Unthrottled**,
    on a `ManualClock` moved to the next frame as soon as every stream
    shows the one it is at, through the file once or for 30 s: what the
    engine can do. **Real time**, on a `SystemClock`, playing from the
    start again at the end, a seek every loop: what plays.
  - Each full second gives the frames decoded (per stream) and shown;
    the real-time pass also counts `Dropped`, `DecodeDropped` and late
    presents, a present whose frame had ended before the time it was
    presented for. A note gives every stage's p50 and p95 over the
    real-time pass (from samples gathered as they come, since the
    engine keeps only 256 a stage), the loops, the UI ticks missed and
    each stream's decode path.
  - **The gate**, for `bench_playback_realtime_5k7_8bit` and `_10bit`
    on hw-test's 20 s perf clips (D37), on the hardware kind `Auto`
    picks from doctor's checks: no drop and no decode-drop after the
    first second of 60 s in real time, every unthrottled second
    decoding at least 1.2 × 29.97 frames, and every stream on that
    kind throughout. The rows are recorded before the gate judges, so a
    failing run's numbers are in the report. *Updated by D42:* the
    gated run plays as the app does by default, Vulkan Video's frames
    kept on the GPU (path B) where the device can be shared, and `Auto`'s
    copy path is then recorded.
  - The other kind, where doctor says it decodes the format, and
    software are recorded, 20 s each, as are `bench_playback_realtime_8k_8bit`
    (synth's 8K perf clip), `bench_playback_x5_raw` (the longest file
    of each X5 recording mode, both lenses) and the stitched samples
    outside the criterion. `bench_playback_stitched_samples` gates a
    stitched equirect of 5.7K at 30 fps or less as the perf clips are,
    with 1.2 × its own rate.
  - A run that only records and fails is a note saying why. Where the
    GPU (a CPU adapter is none), hardware decode of the format, the
    perf clips or the samples aren't there, a benchmark records what it
    can and skips with the reason; `Auto` picking software is a skip
    that quotes its reason.
  - `bench_perf_clips_software_decode` records each perf clip's
    software decode rate, which hw-test holds against "too easy". A
    clip that wasn't made is a row "not measured" with the reason, and
    the others are measured; it skips only when there is none.

Where this differs from the plan:

- **Keyed by clip time, not pts.** The plan keys the cache by (stream,
  pts). Clip time orders a stream's frames as pts does (D29: clip time
  is pts less `origin_pts`, times `time_base`). The playhead, `ahead`
  and the presenter are all in clip time, so the cache compares frames
  with them directly, with no time base. The key is `VideoFrame::time`,
  exact.
- **The window.** The plan bounds the frames ahead by min(ahead × rate
  × frame_bytes, budget / 2). Here the bound is time (`ahead` past the
  playhead), so variable-rate streams need no rate, plus bytes (half
  the budget, split between the streams), counted from the nearest
  frame out. A gap left in the window by an eviction or a seek is then
  filled before anything farther ahead is decoded.
- **Frames past the window can be evicted.** The plan evicts frames
  ahead "only after a seek moves the playhead past them". After a seek
  back, the frames decoded before it are all ahead. Under the plan's
  rule they would hold the budget, the window couldn't fill, and the
  decode worker would wait for good. Here they are evicted, farthest
  first, but only after every frame behind.
- **Over budget, by a minimum.** The plan says only that a budget too
  small "still plays". Here the cache keeps each stream's current
  frame and window even past the budget, evicting everything else
  first. The window's half of the budget bounds it, beyond its nearest
  frame.
- **Frames behind never wait.** The plan's back-pressure covers the
  frames ahead. A frame at or behind the playhead (a seek's landing,
  a step back) is let in by evicting farther history, or dropped.
- **Stop and wake.** The plan's wait has a timeout. Here it is 20 ms
  slices that check a `StopToken`, so a superseded seek's worker stops
  within one slice, and `close()` at shutdown ends every wait.
- **The cgroup cap** can go below the 512 MiB floor, as above, rather
  than being clamped back up: the floor is for small machines, and
  memory a limit doesn't leave can't be used whatever the floor says.
  Ancestors' limits count too, up to the mount's root, which the plan
  didn't say.
- **A recheck counts the cache's own frames as free.** The plan
  re-derives Auto from the memory available every 5 s. Read with the
  cache full, that is a quarter of less each time, and the budget sank
  below the plan's table, evicting at each recheck.
- **Pressure leaves 1 GiB.** The plan shrinks the budget below 1 GiB
  available. Here the cache holds no more than leaves 1 GiB of what it
  and the rest have together, and at least a quarter of that, so the
  budget doesn't swing as the cache's own evictions lift the pressure.
  It applies to an explicit size, and to a cgroup's room, too.
- **A cgroup's use is its working set**, `memory.current` less
  `inactive_file`, so `auto_budget` takes `memory.stat`'s text as a
  fourth argument. The plan's `memory.current` counts page cache the
  kernel would reclaim first.
- **A request's landing is pinned** in the cache while its request is
  the target, past the budget by a frame a stream if it must be. The plan has no
  such rule; without it a keyframe seek back with the cache full never
  landed.
- **PerfStats keeps its rings in atomics.** The plan puts each stage's
  ring in a `Mutex` that the UI thread `try_lock`s. Here each sample is
  an `AtomicU32` (an `f32`'s bits) and the ring's count is a
  `fetch_add`, so recording and reading never lock, and the UI thread,
  which records `UiFrame` and `RenderCpu` itself, can record without a
  second path. A read that overlaps a write may see the sample just
  replaced instead of the new one, which doesn't change an overlay.
- **`Player::new` takes its parts.** The plan's `new` takes the
  backend, an `Arc<Gpu>`, a `SlotRing`, the audio factory, the config
  and the repaint callback, and returns a `Player`. Here
  `Player::new(PlayerParts, PlayerConfig)` returns a `Result`:
  - starting the upload thread can fail, and a `Player` without it
    would never show a frame;
  - the parts add the clock, which the plan had nowhere to give and the
    headless runs need to be a `ManualClock`, doctor's checks if the GUI
    has them, and the render node;
  - the `Gpu` goes by value, since cloning it shares wgpu's handles;
  - the player makes its `SlotRing` from `gpu_slots`, so the ring and
    the setting can't disagree, and lends it out with `slots()`;
  - the audio factory and the repaint callback are optional: slice 6
    brings the first, and a headless run needs neither.
- **`present` returns `Option<Presented>`**, not `Option<Arc<GpuFrame>>`.
  It gives a `ShownFrame` per stream (its slot, its frame's time, pts
  and run, and the `Arc<GpuFrame>`), whether any changed since the last
  call, and the time picked.
  - The X5's raw files hold two video streams, one per lens, which the
    viewer stitches, so one frame isn't enough.
  - A paused viewer that knows nothing changed needn't repaint.
  - Slice 7's paint callback takes `ShownFrame::gpu`. While it holds a
    clone, until eframe has submitted the draw, the slot isn't reused.
- **`open_streams(path, streams)`** opens several video streams, by
  index. `open` is `open_streams(path, vec![None])`, the best one.
- **Seek kinds** are media's `SeekMode` (`Exact` or `Keyframe`): the
  plan's `SeekKind`, under the name it already had.
- **`DecoderPreference::Only(HwKind)`** takes the place of the plan's
  `VaApiOnly`. Amendment 9 makes Vulkan Video a hardware kind like
  VA-API, so either can be asked for alone. `Auto` picks by doctor's
  checks rather than in a fixed order, as amendment 9 asks.
- **`join`'s budget is for all the threads**, not 2 s for each: with
  five threads, a stuck backend would hold the GUI's exit for 10 s.
  Threads still running when it is spent are named in the report and
  left detached, since the process is exiting.
- **The snapshot on contention.** The plan gives the previous copy.
  Here only the part the threads write (each stream's status, the
  budget, the GPU error) is the previous copy. What the UI thread holds
  or reads with atomics is read each time: the state, the clock, the
  frames shown, the slots, the counters, and the cache's numbers when
  its lock is free. `fresh` says whether the threads' part is new.
- **One driving thread.** The `Player` is `Send`, not `Sync`. The UI
  thread's state (the target, the frames shown, the intervals) is in a
  `RefCell` that the `&self` methods borrow, so it needs no lock. A
  call made while another is under way (a repaint callback calling
  back in) returns at once and does nothing.
- **The present latency** is one UI frame: the median of the last 32
  intervals, capped at 50 ms. What vsync and the compositor add can't
  be measured headless; slice 7 can measure it. Hitches are judged
  against the median itself, as the plan says, not the capped latency.
- **The A/V offset applies while playing.** The plan adds it to the
  time picked for, always. Paused, that showed the neighbour of the
  frame a frame-exact seek or step put up, once the upload thread
  brought it up. The setting's doc had the sign backwards: a positive
  offset puts video ahead of the audio.
- **Two streams on few slots.** The plan keeps every old frame up until
  every new one is Ready, which takes two slots a stream. Below that
  (gpu_slots' floor of 3 with the X5's two lenses, or a slot Dead) each
  stream's frame goes up as it comes, and the upload thread's share is
  one slot while it waits, so the late stream finds one. The two lenses
  may then show frames of different times after a seek, until the late
  one's frame is up.
- **Steps add up.** The plan says nothing of a step made while a
  request is on its way. Here it goes on from where that lands.
- **Slots** keep their state and a version in one `AtomicU64`, not an
  `AtomicU32`, so that a slot freed and filled again between the
  presenter's read and its swap isn't taken for the frame it held.
  - The plan's "Released" is a Free slot whose `GpuFrame` a draw still
    holds (`SlotStats::held`). Dead is a slot out of memory.
  - Freeing covers more than a stale run after a seek: it covers any
    Ready frame no longer wanted.
- **The preroll's 2 s limit**, and the switch to `SystemClock` with a
  notice (plan section 8.4, step 6), need audio, and come with slice 6.
  The preroll itself is here, through `AudioOutput::ready`.
- **The preroll waits for video too.** The plan's step 6 resumes once a
  Ready slot holds the target. Here it waits for the frames after it
  as well (above), which cost a seek about two frames' decoding while
  playing and none paused, since H1 showed the target alone dropping
  frames after every seek a decoder only just keeps up with.
- **The hardware device** isn't the player's to choose: the
  `FfmpegBackend` it is given opens the devices. The GUI is to make it
  on the rendering GPU's node (`FfmpegBackend::on_node`), so that
  decoding runs where doctor's checks ran.
- **The benchmarks' unthrottled pass** is the plan's "unthrottled
  per-second minimum" made concrete: a player of its own on a
  `ManualClock`, rather than the real-time player's clock let go, so
  that its seconds count the engine's work and nothing of the 60 Hz
  loop's. The plan's 1.2 × 29.97 is kept for the 30 fps perf clips (36
  would be 1.2 × their own rate), and the stitched samples use their
  own.
- **The benchmarks gate on Auto's pick**, the decoder the GUI will use,
  and record the other kind and software; the plan names "the path the
  backend picks" only. Late presents, the 8K perf clip and the
  software rows are additions. The gated run also fails if a stream
  fell back to software, which would otherwise pass on a fast CPU.
- **`never_blocks`' bound.** The plan asks that every UI iteration take
  under 2 ms.
  - Here each iteration's time is its wall time less the time the
    kernel kept the thread waiting to run, the run-queue wait of
    `/proc/thread-self/schedstat`. The 99th percentile of that must be
    under 2 ms and the slowest under 10 ms, and the wall times' median
    under 2 ms.
  - Measured: with 4 busy loops beside the test on this 4-CPU box, the
    storm's 99th percentile came to 4 ms of wall time (4.4 ms with 6),
    every one of those iterations a preemption. Less the waits to run,
    its 99th percentile stayed between 118 and 189 µs and its slowest
    at 310 µs or under.
  - This box is a VM whose host takes its CPUs away now and then (4543
    ticks of steal in 3 h 51 min), which no run-queue wait shows. The
    10 ms ceiling leaves room for that, and still fails a wait on one
    of the storm's 50 ms decodes.
  - The guard makes a wait on a lock, a channel or a join on the marked
    thread a panic anyway, so the times are there to catch work that
    grows, not waits.

Why: as the plan's D32 says. PLAN requires that the UI never block and
that the cache be bounded and configurable. An egui-free crate is what
M2's export and the benchmarks reuse. `try_lock` turns contention into
one repeated frame instead of a stall. Clippy's configuration is per
crate and can't see into other crates, so the runtime guard, with its
negative control, covers what clippy can't. The cache's two lists of
evictable frames (behind, then ahead past the window) keep what the
next second of playback and a step back both need, and the window by
time is what the presenter asks for.

For the engine, beyond the plan's reasons:

- One request at a time, the latest winning, each with its own token, is
  what keeps a seek storm to one decode.
- The UI reaches the threads only through unbounded channels, the
  requests' tokens and a `try_lock` of the cache's playhead, and reads
  what they did through the slots' atomics and a `try_lock` of the
  status. So no command or read can wait.
- Picking frames by time, not by index, is what makes the presenter
  right for variable frame rates, and the same for every stream.
- Counting drops by run places, where a run says how many frames lie
  between, and by time only where it can't, keeps `Dropped` and
  `DecodeDropped` exact for a constant rate.

Tested:

- `core::clock`: a system clock runs only while playing; a seek shows
  its time exactly; instants before the clock was made work; a sum past
  what's exact rounds to a nanosecond; a manual clock moves only when
  told and running; frame steps land on frame times; a reader never
  sees a torn write from two writers; and a proptest
  (`a_system_clock_adds_up`) that whatever the plays, pauses and seeks,
  the clock shows the time they add up to. Both proptests here pass at
  `PROPTEST_CASES=100000` (the cache's in 181 s).
- `core::blocking`: unmarked threads may block; the negative control,
  `a_marked_thread_panics_when_it_would_block`; this build's policy
  panics in tests; the mark is per thread and comes off; the log policy
  counts and goes on. Media (`the_ui_thread_may_not_open_or_probe_media`),
  render (`the_ui_thread_may_not_open_a_device`) and core's `fs`
  (`the_ui_thread_may_not_write_files`) each check a marked thread
  panics before it touches anything.
- `crates/playback/tests/cache.rs`:
  - frames link by run and place; tied frames keep the later one, and
    links pass over the tie; a decoder that numbers its runs afresh
    makes no false link;
  - eviction takes the farthest behind first, then the farthest past the
    window; the window is half the budget and `ahead`; a budget too
    small still plays and says so;
  - the producer waits at the limit and goes on when the playhead moves;
    a waiting producer stops with its token and at `close`; a change
    wakes a waiter;
  - a pinned frame stays until it is let go
    (`a_pinned_frame_stays_until_it_is_let_go`): evicted neither as the
    farthest behind nor past the window, let in past the window, and
    gone once unpinned, re-pinned or cleared; and over the budget by
    one, a seek back that leaves a frame past the window evicts
    nothing, and that frame offered again goes (`Dropped`);
  - the negative control, `the_ui_thread_only_tries_the_lock`: on a
    marked thread `try_stats` and `try_set_playhead` work, and every
    locking method panics with its own words, naming the test's line;
  - the proptest `the_cache_keeps_its_rules`, against a model, over runs,
    single frames, pins and unpins, playhead moves, budget changes and
    clears on two streams. Bytes and frames are counted exactly and
    never pass the budget but by the pinned frames; the window and the
    current frames are never evicted, except where a new stream or a
    nearer frame changes them; the frames evicted are exactly those the
    model's rules evict, in their order, at every step that evicts;
    `Full`, `Stored`, `Known` and `Dropped` come exactly when the rules
    say; and the links are exactly the shared runs of adjacent frames
    held, through every eviction. With pins it passes at
    `PROPTEST_CASES=100000` in 24 s of a release build, eight runs in a
    row. Before that, runs at that count found the model wrong, not the
    cache, in four ways, each a state only a pinned frame past the
    budget reaches: a playhead move, a frame turned away (`Full`) and
    letting go of a frame not pinned evict nothing, so a cache a move
    leaves over its budget keeps frames the rules would evict until the
    next step that evicts (`check` allows that and nothing else); and a
    frame held already, offered again in that state, can be the one its
    own offer's eviction takes, `Dropped` though it is ahead of the
    playhead. `Insert::Dropped`'s doc said only "behind the playhead"
    and now says that too, and `a_pinned_frame_stays_until_it_is_let_go`
    shows it. The cases are kept in `cache.proptest-regressions`.
  - Eleven faults put into the cache by hand were each caught by the
    proptest: a window frame evicted, the cap taken as the whole budget,
    no eviction, links kept after their frame went, the current frame
    unprotected, a `Known` frame counted twice, the time limit ignored,
    the nearest frame behind evicted first, the nearest frame past the
    window evicted first, frames past the window evicted before those
    behind, and one frame too many evicted. The nearest-behind fault
    passed until the model evicted by the rules itself.
- `playback::budget`: huginn's 128 GB take the cap, 8 GiB or 345
  frames of 5.7K NV12; odin's 32 GB with 24 GiB available take a
  quarter, 6 GiB or 258 frames, as the plan's table has it; a small
  machine keeps the floor; a container's limit caps it, below the
  floor too, and to 0 past its limit; `max` is no limit; malformed text
  says nothing; the first `MemAvailable` line counts; the flag, the
  environment and Settings, in that order; a recheck shrinks under
  pressure; a recheck counts the cache's own frames as its own
  (`a_recheck_counts_the_cache_s_own_frames_as_its_own`: eight
  rechecks, each read with the cache full to the last budget, keep
  odin's 6 GiB, a 4 GiB container's 1.5 GiB and a set 2 GiB; without
  the fix odin's went 6, 4.5, 4.875 … 4.8 GiB); a recheck under
  pressure settles (`a_recheck_under_pressure_settles`: with 1434 MiB
  available before playback eight rechecks keep 410 MiB, where the
  first rule went 512, 358, 512 … MiB; a set 30 GiB with 24 GiB
  available keeps 23 GiB; a set 8 GiB in a container with 3 GiB left
  keeps 2 GiB); the page cache a cgroup would give back is room (a
  4 GiB container at its limit, 3 GiB of it `inactive_file`, takes
  1.5 GiB, and none without `memory.stat`; active page cache is use);
  the tightest cgroup up a fake tree counts, with an ancestor's
  `memory.stat`; a cgroup namespace's limit at the root counts
  (`0::/`, and a cgroup below it); this machine has a budget.
- `playback::perf`: the ring keeps the last samples in order; counters
  add up across threads; percentiles by the nearest rank.
- The engine, on lavapipe and on a `ManualClock` wherever wall time
  would make a test flaky (`crates/playback/tests/engine.rs`, 26
  tests):
  - the presenter shows the latest frame at or before the clock, on a
    real variable-rate H.264 clip through `FfmpegBackend`;
  - frames passed over while playing count as dropped: exactly 20 for a
    clock moved two frames at a time, each frame waited for, then as
    many as were passed over (32 in the last run) while it moves on
    without waiting. A seek or a step while paused drops nothing;
  - a keyframe seek to frame 45 shows the keyframe, 40, sets the clock
    to it, and plays on from it;
  - hitches: 40 presents 80 ms apart, a steady UI under 20 fps, count
    none, and one 200 ms gap counts one;
  - a decoder 2 ms a frame, with no keyframe in reach, whose clock leaps
    from frame 0 to 300 catches up without making the frames it passes:
    the cache holds 0 to the window's last frame before the leap and
    300, and `DecodeDropped` is the frames between. The test asserts
    300 less that frame less 1; the window ended at 30 or 31 by timing
    over the runs, so the count was 269 or 268;
  - a slot is reused only once nothing else holds its frame. With a
    clone held, as a paint callback would hold it, the slot is Free with
    2 holders after twenty frames, and its texels, read back, still
    hold its frame's index. Let go, it is written again. With the strong
    count check taken out of `claim`, this test and the ring's own fail;
  - a seek keeps the frame on screen until the new one is Ready (242 ms
    on a decoder that takes 30 ms a frame), then frees the old run's
    slots, and playback goes on from there;
  - steps of one frame either way are instant, with no request to the
    worker, when the slots hold the frame; longer steps and steps back
    from a seek follow the cache's links, or decode where the cache
    holds nothing; a step of 40 frames past a window of 10 lands, the
    worker moving the playhead as it goes;
  - a step made while a seek or a step is on its way goes on from where
    it lands, on a decoder 30 ms a frame: a seek to 207 then a step of
    1 shows 208, 207 never shown; two steps of 5 go 10; a seek to 230,
    a step of 1 and one back show 230. A keyframe seek to 213 then two
    steps of 1 show 210, from its keyframe 208; before the re-review's
    fix they showed 215. `player::tests::steps_that_supersede_a_seek_before_its_worker_starts_it_land`
    holds the cache's lock across that seek and the steps, on a thread
    that panics if it blocks, so the seek's playhead can't reach the
    cache and the steps supersede the seek before its worker starts it;
    without the step setting the playhead it stuck on frame 0 every
    time;
  - two instant steps before a present go 2 frames, with no request to
    the worker, and a step of 1 and one back come back;
  - with an A/V offset of ±50 ms, a paused exact seek to 10 shows 10
    over 100 presents, with the clock at 10, and playing, the time
    picked is the clock's plus the offset;
  - two streams, as the X5's lenses: on three slots a seek and steps of
    1, 5 and −1 land on both (`two_streams_on_three_slots_seek_and_step`),
    and on four with stream 1's decoder 500 ms a frame and 300 ms a
    seek, seeks to 40, 10 and 70 do
    (`two_streams_seek_with_the_second_decoder_behind`). Both failed
    without the upload thread's share of one while waiting; the first,
    and `player::tests::two_streams_land_with_a_slot_dead` (four slots,
    one Dead), without the presenter showing each stream's as it comes.
    On three slots with the decoder opened first failing its seek while
    its next frame holds the third slot, the other's frame for the seek
    lands (`two_streams_on_three_slots_seek_with_one_failing`); it
    stuck when the failed stream kept its slots, the re-review's
    mutation M3, which every test passed before. On three slots with
    the cache full (16 frames, 5 ms a frame), keyframe seeks back to 45,
    29, 21, 13 and 5 show 40, 24, 16, 8 and 0 on both streams
    (`two_streams_keyframe_seek_back_on_three_slots_with_the_cache_full`,
    and `player::tests::two_streams_keyframe_seek_back_with_a_slot_dead_and_the_cache_full`
    on four slots, one Dead). With a landing unpinned once in a slot,
    both stuck at [40, 60] (the re-review's finding). Playing on three
    slots with the second decoder 150 ms a frame, frames 1 to 12 show on
    both (`two_streams_play_on_three_slots_with_the_second_decoder_behind`);
    without the share of one while a frame at the playhead waits for a
    slot it stuck at [1, 0] in 16 of 16 runs;
  - a keyframe seek back with the cache full lands on its keyframe: 8
    frames of budget, played to 60, then keyframe seeks to 45, 37, 29,
    21 and 5 show 40, 32, 24, 16 and 0, with the clock there. It failed
    without the pins;
  - a fault injected at frame 10 of a VA-API decode (`FaultBackend`,
    with media's `fault-injection` turned on for playback's tests) falls
    back to software. Every frame from 0 to 20 is shown in turn, none is
    dropped, the snapshot shows the fallback and the decode path, and
    one `FellBack` event comes;
  - `Auto`, with doctor's checks saying that Vulkan decodes H.264 here
    and VA-API doesn't, picks Vulkan, which falls back on lavapipe, and
    the snapshot and the events say so, with the fallback's reason. The
    backend hands every Vulkan decode FFmpeg's device on lavapipe, by
    name, so that a machine whose GPU decodes H.264 with Vulkan Video
    (odin, where hw-test runs Tier 1) falls back too (D38: a render
    node that matches no GPU still takes the first GPU listed);
  - with an `AudioOutputFactory`, video follows the audio's clock, and
    after a seek it waits for the audio's preroll, Seeking, before the
    clock runs from the seek's time; seeks made while the audio opens
    leave its open alone;
  - `set_config` reaches the upload thread (the budget, in the cache and
    the snapshot) and the slots;
  - risk 11's acceptance: 60 frames of 5.7K (5760 × 2880, 24 MB each)
    through a 256 MiB cache and four slots, frame by frame. Every frame
    is shown in turn and none dropped. The cache peaked at 237 MiB and
    never passed its budget, with no "too small" notice and no slot
    dropped. It took 7.7 s; the upload's CPU time on lavapipe was
    125 ms at the median and 150 ms at the most.
- `crates/playback/tests/never_blocks.rs` (plan section 8.6), on a
  thread marked with `OnBlock::Panic`:
  - **gated**: a backend gated forever, and 3 s of a 60 Hz UI loop with
    a seek every fifth iteration and play and pause toggled. Iterations
    took 96 µs at the median, 179 µs at the 99th percentile and 248 µs
    at the most. The state was only Opening or Seeking. After the
    release the first frame came up in 1.3 ms;
  - **the storm**: 1000 seeks in 2 s, on a decoder that takes 50 ms a
    frame. Iterations took 128 µs at the median, 199 µs at the 99th
    percentile and 264 µs at the most. The last seek's frame came up.
    One of the 1001 requests decoded to completion and 1000 were
    superseded, and the player was Paused at the end. At most 2 plus
    the gaps of a frame's decode (50 ms) between seeks may decode to
    completion: the open's first frame, the last seek, and a seek that
    nothing superseded for a frame's decode, as a preempted UI thread
    allows. The bound was "fewer than 100", which a worker ignoring its
    stop token passed with 8; it fails the bound now, with no gap;
  - **shutdown**: a player stuck at the gate joins cleanly, in 12 to
    160 ms over the runs, its upload, open and decode threads all
    joined, within the plan's 2 s. A player dropped while stuck closes
    its cache, the gate stays shut, and its open and decode threads
    end: the last holder of the backend lets go. With `Player`'s `Drop`
    taken out, the open waited at the gate for good, which the test
    checked nothing of before;
  - **the negative control**, `a_blocking_snapshot_on_the_ui_thread_panics`:
    `snapshot_blocking` on the marked thread panics with "taking the
    player's status lock would block the UI thread", and a slot's
    `gpu_frame` panics too, each naming the test's line.
  - With 4 busy loops on the 4 CPUs, both binaries passed five runs in
    a row, the engine's in about 20 s.
  - Every engine and `never_blocks` test but the stuck one ends with
    `common::join`: 10 s for the threads (`JOIN`), failing with the
    `ShutdownReport`. Under a build and 4 busy loops, `join(2 s)`
    failed 1 to 3 tests a run, every one with the upload thread still
    waiting for lavapipe, and printed nothing.
- `playback::slots`: a slot goes round its states and is claimed only
  when the ring alone holds it; a view of a slot that moved on is
  refused; a slot without memory is out for good; slots past a smaller
  setting give their memory back.
- `playback::decoder`: `Auto` picks the kind doctor found working, for
  each pair of results and on a discrete GPU or not; it decodes in
  software what no check covers; set preferences are kept.
  `doctor::check_format` maps streams to the checks that cover them.
- `frames_between` counts by run places, else by time.
- `crates/playback/tests/cache.rs` gains `an_offer_whose_token_stopped_puts_nothing_in`,
  and its negative control covers `try_insert_until`. The cache's
  proptest passes again at `PROPTEST_CASES=100000`, in 27 s of a release
  build.
- Three faults found while the engine was written each have a test that
  fails without its fix: a worker of a file closed meanwhile could put
  a frame into the next file's cache, between the next open's clear and
  its own stop (`an_offer_whose_token_stopped_puts_nothing_in`); a seek
  made while the audio opened stopped the audio's open, since both took
  the requests' token (`a_seek_while_the_audio_opens_keeps_the_audio`,
  now that opens have their own `StopSource`); and the presenter put
  the playhead back to a step's start once, under the worker that had
  moved it on, which left the step waiting for room for good
  (`a_step_past_the_window_ahead_lands`). A fourth, a keyframe seek
  setting the clock to the time asked for rather than the keyframe's,
  has `a_keyframe_seek_shows_the_keyframe_at_its_own_time`. A fifth, the
  upload thread keeping an explicit size whatever the memory, against
  `budget::recheck`'s rule above, has
  `player::tests::a_set_budget_shrinks_too_when_memory_is_short`, on a
  reading of 512 MiB available.
- The engine's review found 19 faults, all fixed or corrected in the
  docs, each with a test that fails without its fix where one can show
  it (the tests above): two streams deadlocked on GPU slots after a
  seek or step whenever fewer than two slots a stream were live, or
  the second decoder came late; a keyframe seek back with the cache
  full never landed; two Tier 1 tests took odin's Vulkan Video for none
  (D37); the seek storm's bound couldn't fail; a step on its way lost a
  seek, and an instant step didn't move the next one's base; the cgroup
  cap missed a namespaced container's limit; a recheck counted the
  cache against itself; xtask's machine tests raced on one fixture
  directory (D37); the tests' 2 s joins failed under load and printed
  nothing; the dropped-player test passed without `Drop`; a block on
  the UI thread named the helper, not its caller; frames alive past the
  budget went unsaid; a paused frame moved with the A/V offset, whose
  doc had the sign backwards; hitches were judged against the capped
  latency; a doc comment was on the wrong function; and the catch-up
  count was stated as fixed.
- The benchmarks' harness runs in Tier 1
  (`the_bench_harness_plays_on_lavapipe`): a second of 30 fps H.264
  through both passes on lavapipe in software, on a marked thread. All
  29 frames after the first came up unthrottled; the real-time pass
  counted its 2 seconds, looped twice in 2.5 s and gathered the upload,
  render and UI stages. It checks what the harness counts, not how
  fast, and passed three runs in a row beside 4 busy loops. Run once by
  hand on lavapipe with doctor's checks faked to say Vulkan decodes
  H.264, the gated path recorded every row and note, and the gate
  failed as it should, naming the fallback to software and the drops
  by second.
- On this box (no GPU), with `SPHERECUT_TIER2` set and the X5 samples,
  each benchmark skips with its reason: no perf clips (hw-test makes
  them, except with `--quick`) or a perf clip not found, no stitched
  equirect among the samples, and "no GPU: the adapter
  SPHERECUT_ADAPTER=auto picks is a CPU, llvmpipe".
- The third part's first `cargo xtask check` failed
  `frames_passed_over_while_playing_count_as_dropped`. Of 18 more runs
  of the engine binary, two failed it again, one of them
  `playback_after_a_seek_waits_for_the_audio_preroll` too; 40 runs of
  the first test alone passed. In the
  first, the presenter's playhead for frame 8 had found the cache's
  lock taken, and the test waited 20 s for frame 10 to come up in a
  slot without presenting again: the cache kept the playhead at 6, so
  the upload thread wanted 6 to 9, never 10. In the second, a snapshot
  that found the status lock taken was the copy from before, the empty
  default, with `has_audio` false (`fresh` says so). The tests now
  present while they wait and read fresh snapshots (`common::snapshot`,
  which the benchmarks' stream rate and decode paths use too), and the
  presenter asks for a repaint when the cache's lock loses its playhead
  (`a_playhead_the_cache_was_too_busy_for_asks_for_a_repaint`, which
  holds the lock over a present on a marked thread and fails without
  it). Then 20 runs of the engine binary passed, and 5 of each
  playback binary beside 4 busy loops.

Revisit if: H1's bench or the 256 MiB-budget 5.7K run shows decode
waiting on the cache while the window has room, or the window by time
starving a stream with large frames; a cgroup limit that sits on an
ancestor isn't seen in a Flatpak; or the overlay needs samples that an
atomic ring can't give (more than one value per sample).

For the engine: H1's real-time benches show the presenter dropping
frames with decode and upload keeping up, or catch-up starting too late
or too often; a GUI's paint callback holding slots so long that the
ring runs dry; the present latency of one UI frame being visibly off
the vsync's on the GUI (slice 7); or `never_blocks` failing its 10 ms
ceiling on a machine that isn't a VM.

*Updated by D54 (M2.6):* the player plays a span when given one
(`Player::set_span`, a `PlaySpan` of start, end and loop): it stops on
the last frame before the end or loops to the start, and a play at or
past the end starts at the start. Opening a file clears it, and
`Player::close` empties the player.

*Updated 2026-11-11 by D67 (M3.8):* `Player::open_locked` opens a
camera's two lenses as a frame-locked pair, which changes five things
above for that pair alone:

- **Slots.** The ring uses all six slots from the lock until the next
  open or a close, an unlock included, whatever `gpu_slots` says.
  Fewer than two live slots a lens unlock the pair (`LockRefused` with
  `"slots"`), whether a slot dies or the lenses lock on a ring whose
  slots died before. "Two streams on few slots" then applies, as it
  does to unlocked streams.
- **The present.** It shows both lenses' slots at one clip time or
  neither (`lock::pick_pair`), never a lens's frame as it arrives.
- **The cache and catch-up.** The cache runs from the group base, the
  newest time both lenses hold at or before the playhead, and the
  group has one catch-up time.
- **The end and fallback.** The pair ends at its shorter lens, or at
  the last frame of a lens that can't decode on. A hardware failure
  falls back to software on its own lens alone.
- **The counters.** `PerfStats` gains `unpaired_presents` (over every
  stream, locked or not), `pair_resyncs` and the `pair_wait` stage.

Two of the lock's review fixes reach every player, locked or not:

- **Skipped.** The frames passed over while the clock runs count as
  `Skipped` (`Counter::Skipped`, `"skipped"`) up to the presents'
  cadence, one fewer than the clip's frames in the median present
  interval, rounded up, and as `Dropped` only beyond it. A 120 fps clip
  at 60 Hz skips one frame a present and drops none, where before it
  dropped half its frames. A locked pair counts both once a pair, other
  streams once a stream (D67).
- **After the end or a failure.** A worker that reached its stream's
  end or failed is idle until a request comes, as before; a seek or a
  step the cache answers now takes it on from the end of the run its
  landing is in, unless that run reaches the last frame, when it stays
  ended and says `StreamEnded` no second time. After a failure its
  decoder is sought there first. Under the old rule (`is_idle`) a
  request the cache answered left the worker idle, so play froze at the
  end of that run, on one stream as on a pair.
  `Player::old_idle_rule(true)`, doc-hidden, puts it back for the
  tests' controls.

*Updated 2026-11-11 (review-fix slice):* "out of memory, making or
writing a slot, kills that slot" now means the slot's own memory (F118).
Path B's copier takes a buffer from its pool, or allocates one, for each
copy out of FFmpeg's image; when the copier runs out of memory, the
frame alone is downloaded and uploaded as bytes, with a warning, and
neither the slot nor zero copy for later opens is given up
(`upload::fallback_for`). The copier's other failures are told apart
too (F117): a timeout or a lost device is the GPU's failure
(`GpuFailed`), not a refused frame.

*Updated 2026-11-13 (the VA-API stall slice, D79):* `PerfStats`'
stages now end `AvOffset`, `PairWait` (M3.8, D67) and `Drain`: the
time a VA-API decoder spent waiting for the pictures it had queued on
its device before a frame's download (and, with `picture`, after the
packets sent for it), recorded only for a frame whose drains took some
time. Four counters follow `PairResyncs`: `DrainWaited` (surfaces
synced that weren't ready, a sync of 0.5 ms or more), `DrainErrors`
(syncs that failed), `DrainOverflow` (surfaces a decoder forgot past
the 64 it keeps) and `DrainUnavailable` (decoders asked to drain on a
VA-API device that found no `vaSyncSurface`). `PerfStats::drain_waits`
is a histogram of surfaces waited for a download (`DrainWaits`, 65
buckets, the last for 64 or more). `PlayerConfig::vaapi_drain` takes
its default from `SPHERECUT_VAAPI_DRAIN` (`download` unless set) and
goes in each decode worker's `VideoRequest`, and
`DecodeStats::last_download_ms` is the copy alone, without the drain.

## D35. Audio and A/V sync

*2026-10-30, M1 slice 6. The M1 plan's D33 (section 9), adjusted to
what was built: the file's audio decoded onto the clip's time axis, an
output crate whose clock is the sound card's, and the engine's video
following that clock. The GUI's notices and the overlay's numbers are
slice 7's and 8's; the device itself is tested in H2.*

What:

- **Decoding** (`media::audio`, `FfmpegAudio`, through
  `MediaBackend::open_audio`).
  - Its own confined demuxer and decoder (D24), opened by the codec id
    as an int, with the sample format and channel layout read as ints
    (D11). The first audio stream with a decoder, unless the request
    names one; a file with none is `MediaError::NoStream`, code
    `no_stream` in the CLI contract.
  - Out comes packed f32 at the output's rate and channel count, in
    chunks placed on the clip's axis: output sample `s` is clip time
    `s / rate`, and clip time 0 is the first video stream's first
    presented frame (D29), which the request gives as `origin` (`None`
    puts 0 at the audio's first sample). Samples before 0 are dropped,
    and audio that starts after 0, or after a seek's time, is led by
    silence, so chunks follow each other without a gap.
  - libavcodec removes AAC's priming and the demuxer applies edit lists.
    The last frame's padding (AAC codes whole frames of 1024) is cut
    where the packets' durations say the stream ends. *Updated
    2026-11-12 (M3.5):* libavcodec removes the priming where the demuxer
    says how much it is. FFmpeg 9.0's MP4 demuxer reports AAC's, so a
    Matroska remux carries it as a CodecDelay, and 8.1's and 9.0's
    Matroska demuxers have it dropped at open only, not after a seek
    (6.1's and 7.1's drop nothing). So nothing from before the stream's
    first sample, where the open found it, is handed out, even when a
    seek decodes it again.
  - Channels: mono is duplicated and stereo passes through. First-order
    ambiX (`SA3D`, D17) is read as four channels in no order, so that
    swresample can't remix it as 4.0 surround, and decoded here to two
    virtual cardioids at ±90°: L = ½(W + Y), R = ½(W − Y) (ACN, SN3D).
    Anything else is swresample's default downmix to stereo. Stereo then
    goes to the output's channels: averaged for one, into the first two
    of more, with silence in the rest.
  - **The resampling grid.** The resampler only ever starts at an input
    sample a whole number of periods from the stream's first, the period
    being the input rate over the two rates' greatest common divisor
    (147 samples for 44.1 to 48 kHz). There its phase is the one a decode
    from the start has, so a seek's output after its preroll is a
    sequential decode's.
  - **Seeking** goes back to 100 ms before the time (at least two AAC
    frames, for the MDCT's overlap), flushes and decodes; the resampler
    starts at the first grid point in the first frame decoded, and what
    comes before the exact sample is dropped: the next chunk starts at
    sample round(at × rate).
  - **Coarse time bases.** Matroska's are milliseconds, coarser than a
    sample, so each frame's time is rounded. A frame within a tick of
    where the frames before it end is placed there, from the stream's
    first sample, so a seek lands each frame where a decode from the
    start puts it. Each packet's end is rounded too, so the last frame's
    padding is cut only from a frame that goes past its packet's end by
    more than a tick.
  - 50 packets in a row refused make the stream undecodable.
- **The output crate** (`spherecut-audio`).
  - cpal 0.18.2 with only its `pulseaudio` feature: the PulseAudio
    protocol host, a pure-Rust client that reaches PipeWire through
    `pipewire-pulse`, and ALSA, which cpal always builds on Linux.
    `alsa-sys` links libasound, so the ALSA headers and pkg-config are a
    build prerequisite: `cargo xtask check` stops with the install
    command when pkg-config finds no `alsa`, and hw-test's prerequisites
    say the headers block the build. A `[[bans.features]]` allow list in
    `deny.toml` keeps cpal to `pulseaudio` (D21).
  - **The device** (`Output::open_device`, on the `audio-out` thread):
    cpal's default host (PulseAudio when a server answers, else ALSA),
    its default output device, at its default rate and channel count.
    f32 when the device takes it at that rate and channels, else its
    default format, else i32, i16 or i24, converted from f32 in the
    callback with cpal's `FromSample` through a scratch buffer allocated
    when the stream is built. The buffer asked for is
    `BufferSize::Fixed(1024)` (21.3 ms at 48 kHz) clamped to the
    device's range, `Default` when the range is unknown, and `Default`
    again if the fixed size is refused.
  - **The latency** is cpal's `playback − callback` from the callback's
    timestamp, plus the frames already rendered when a buffer is
    rendered in pieces.
  - **The chunk ring** is the plan's: SPSC, 512-frame chunks, about
    500 ms, samples as `AtomicU32` f32 bits, atomic chunk headers (epoch,
    first sample, frames), head and tail Release and Acquire, and a
    decode thread that sleeps 5 ms while it is full. The consumer asks
    for samples by their index (placement), and while the ring is full
    the producer may reclaim the oldest chunk by compare-and-swap if it
    is of an older epoch, since a paused stream's callback may not run
    to drop it. The consumer reads a chunk's header and then its samples
    with the tail checked after each (Acquire fences), and the producer
    writes a slot after a Release fence, so a chunk reclaimed while it
    is read is read again rather than taken as a gap.
  - **The clock** (`AudioClock`, a `Clock`). Its state is one
    `SeqLock<12>` (core's, now public): epoch, base and seek times,
    running, on the system clock, on audio, and the anchor's wall
    instant, time heard, limit and floor.
    - A seek (`set`) and a pause each start an epoch: the decoder seeks
      to its time and the callback drops every other epoch's chunks.
    - Paused, it shows the base time. Playing, it waits at the base
      until the epoch's first audio plays. Then each callback anchors
      it: at the callback's instant the time heard is the buffer's first
      sample less the latency, and the clock runs on from there for at
      most the latency plus two buffers (the end of the buffer written
      plus one more), so a stalled callback freezes it. It never shows
      less than it showed when the anchor was made, so jitter in the
      callback's timing holds it instead of moving it back. That holds
      for a time read at the instant it is read; the presenter reads it a
      present's latency ahead, so it keeps its own hold (below).
    - **The system clock.** When the device is lost, or the callbacks
      stop for 500 ms while playing (`STALL`, a suspended sink), or no
      audio arrives for 2 s after playing starts (`WAIT_LIMIT`), the
      clock runs on the monotonic clock from the time it showed, and
      asks the decoder for audio 300 ms ahead (`RESYNC_LEAD`). A
      callback that finds the clock there plays the sample due when its
      buffer is heard, if the ring has it, and anchors the clock to the
      audio again without a jump; if the audio is more than twice the
      lead late, it asks again from the clock's time.
  - **The callback** (`render`) is the same code for all three outputs.
    It takes no lock, allocates nothing and logs nothing; its numbers
    go to atomics that `audio-out` and `stats()` read. When the ring
    runs dry while playing it plays silence and the clock runs on: the
    next buffer asks for the sample due then, so the samples that
    weren't there are skipped (the plan's underrun debt). A dry spell
    counts as one underrun, and none past the end of the audio.
  - **`audio-out`** keeps the stream, plays it when the clock runs and
    pauses it 200 ms after the clock pauses (so the device's queue is
    silence by then; a stream that can't pause plays silence), runs the
    watchdog every 50 ms, and reads the stream's errors. `Xrun` is
    counted. `DeviceChanged` (cpal 0.18 rerouted the stream to a new
    default device, which goes on) and `RealtimeDenied` are logged. Any
    other error loses the device: the clock goes to the system clock and
    the default device is tried again every 2 s at the same rate and
    channel count, which the decoder already resamples to. A stall that
    lasts 2 s on the system clock drops the stream and opens it again,
    and a new stream gets 2 s to call back before it is opened again.
  - **No device**: `Output::null` runs the callback from an
    `audio-null` thread every 1024 frames on a schedule kept from its
    start, at the schedule's instants (not when the thread wakes), with
    no latency, starting the schedule again when it is 8 periods behind
    (a suspended machine). The engine runs the same code on it.
  - **`FakeAudioDevice`**, for the Tier 1 A/V tests: callbacks at
    scripted instants (a period, a stated latency, stalls, loss and a
    new stream), the real callback and the watchdog every 50 ms of
    scripted time, and a record of each callback (instant, when heard,
    epoch and first sample, fill, first sample value). Scripted time
    runs ahead of real time, so before each callback the fake waits, in
    real time, for the audio that callback will play.
- **The engine** (`playback::audio`).
  - `DeviceAudio` is the `AudioOutputFactory`. On the open worker it
    opens the file's audio once to see that there is a stream the
    backend can decode (`NoStream`: the file has no audio, the event
    `NoAudio`, and video runs on its own clock); then the output, the
    default device or else the null output at 48 kHz stereo with a
    warning, or one given beforehand (`AudioDevice`); then the
    `audio-decode` thread.
  - `audio-decode` waits for `AudioOutput::start(origin)`, which stream
    0's decode worker sends when it opens, then opens the decoder at the
    output's rate and channels and decodes each epoch the clock starts
    into the ring. A seek or decode error ends the epoch there, so the
    clock runs on silence; a decoder that won't open leaves every epoch
    ending where it starts.
  - **The threads are the player's.** The factory gets the player's
    `PlayerThreads`, which starts `audio-decode` and adopts the output's
    thread, so that `Player::join` waits for both within its budget and
    reports them. `audio-decode` ends when the open's token stops (a
    newer open, or the player's shutdown, whose flag interrupts its
    reads and the probe's), and stops the output's thread as it goes
    (`Output::stop`, which hands the thread over without waiting).
    Dropping the output stops both without waiting, so it may be
    dropped anywhere, the UI thread included; a newer open drops the
    last file's outside the status lock, and pauses its clock at once.
  - The player follows the output's clock once the open is done
    (playing it at once if the player's clock was playing), and emits
    `AudioOpened` with the output's numbers. A preroll ends when the
    video target is ready and 100 ms of audio is queued, or after
    `PREROLL_LIMIT` (2 s) without the audio, when the clock falls back
    to the system clock and the player emits `AudioLate`.
    `Player::audio_stats()` reads the output's numbers without waiting.
    The presenter reads the clock a present's latency ahead (D34); while
    playing it never takes a time less than the last present's unless
    the clock went back at its own instant (a seek), since a late
    callback's correction can bring a time read ahead below the one
    read before.
    `play_at`, `pause_at` and `seek_at` take the instant, for tests on
    scripted time.
- **Test clips.** synth's audio clips are AAC without perceptual noise
  substitution (`aac_pns=0`): FFmpeg's decoder fills those bands from a
  random generator that a seek restarts, so a clip that used it would
  decode differently after a seek, at its noise floor.

Where this differs from the plan:

- The underrun debt is placement: the callback asks the ring for the
  sample due instead of counting the samples owed. The effect is the
  plan's, and nothing has to be kept or reset across a seek.
- A pause starts an epoch at the paused time, where the plan froze the
  clock and played silence. Without it the samples queued in the device
  when it paused would not be heard, and playing again would go on from
  after them, a latency's worth ahead of the clock.
- `DeviceChanged` doesn't lose the device: in cpal 0.18 it says the
  stream was rerouted and goes on.
- The clock goes back to the audio from the system clock when callbacks
  come again, without a jump; the plan stopped at the system clock.
- `WAIT_LIMIT` and `PREROLL_LIMIT` are new: a device that takes a stream
  but never calls back, or audio that never comes, would otherwise hold
  video still.
- testkit's `require_audio_device` takes the function that opens the
  device, since testkit has no dependencies.
- The Tier 2 test checks the median latency, not each callback's, and
  up to 400 ms, not 200: on odin it passed at 182 ms on Bluetooth (A2DP,
  the Edifiers Pat listens on) and 64 ms on HDMI, with the clock within
  0.01 and 0.14 ms over 2 s and no xruns, and a weaker link or another
  codec would go past 200, while A/V sync follows whatever latency the
  host reports.

Why: the plan's (section 9.3): the DAC's clock is the master, so video
repeats or drops frames to follow it and there is no drift to correct.
One callback for the device, the null output and the fake device means
the Tier 1 A/V tests run the code that plays. The PulseAudio protocol
host needs no C library and is what Fedora and Arch serve through
PipeWire; cpal's `pipewire` and `jack` hosts link libraries no build
machine should need (libpipewire's development files and libclang, for
`pipewire`). The stream lives on `audio-out`, since building or dropping
one can block on the sound server, and epochs flush the ring without a
lock in the real-time callback.

Tested:

- `synth/tests/audio.rs`, 13 tests on clips synth writes: exact sample
  counts, the tones' pitches, priming gone and the audio on the video's
  axis, seeks equal to a sequential decode within 1e-6 at 48 kHz and
  44.1 resampled, in MP4 and in a Matroska remux, 44.1 kHz resampling
  to exactly 10 s at 48, mono, 5.1, ambiX, the output's channels,
  origins before and after the audio, `NoStream`, a Matroska remux
  with every sample of the MP4's from its first, at one lag within a
  millisecond, at 48 and 44.1 kHz, and `sync-flash-beep`'s beeps within
  1 ms of their white frames.
- The audio crate: the ring's unit tests (placement, gaps and other
  epochs, reclaim, a two-thread stress test, and a reclaim racing an
  epoch's first fill), the clock's (rounding, packing, the floor and the
  limit), `audio-out`'s stall rule (a stalled stream opened again once
  each 2 s), and 13 tests in `tests/clock.rs`,
  most on the fake device: the clock waiting for audio and then running
  by the samples played; never going back, and freezing when callbacks
  stop; an underrun skipping its debt, and the end of the audio not
  counting as one; a seek to round(at × rate), and one past the end;
  a pause and play resuming at its sample; `ready`; loss and a stall
  falling back without a jump and the audio taking over again; the wait
  limit; the null output, its callbacks a period apart; and opening the
  device here.
- `playback/tests/av_sync.rs`, 10 tests through the whole engine, most
  on the fake device (the synthetic backend's audio, the real decode thread
  and presenter): 60 s of scripted time at each of 29.97 and 59.94 fps
  with 44.1 and 48 kHz, the shown frame at every present the one whose
  interval holds the clock's time; a seek restarting audio at
  round(at × rate); a 200 ms decode stall leaving the clock running,
  video continuous and the sample heard after it equal to the clock;
  device loss without a jump over 1 ms; 20 callbacks 30 ms late without
  the time presented going back; a preroll that waits its limit; the
  null output within ±5% over 2 s; `AudioDevice::Default` on the null
  output when no device opens, as here; a file without audio; and the
  audio's threads ending with a newer open and joined, a stuck decoder
  included, by the player's join. A unit test drops an output on a
  marked UI thread and gets both its threads handed over.
- The slice's review found 8 faults, all fixed, each with a test that
  fails without its fix but the last two: a stalled stream was opened again
  every 50 ms instead of every 2 s; a chunk reclaimed while the callback
  read it could be taken as a gap; the time presented could go back up
  to 9 ms after a late callback; Matroska's end cut took 16 samples off
  each of the first frames, and no test caught a broken `place()`; the
  audio's threads weren't the player's (not stopped by its shutdown,
  not in its join or report, joined inside the status lock); the null
  output anchored at its wakeups; the probe's interrupt flag was never
  set; and this entry gave the seek's grid point the wrong way round.
- `audio_output_device_plays` (Tier 2): a 440 Hz tone on the default
  device for 2 s, passing when the clock advances 2.0 s ± 50 ms and is
  monotonic, no callback comes over twice its buffer after the last,
  the median latency is 5 to 400 ms, nothing underran and the clock
  stayed on the device; it notes the host, device, format, buffer and
  latency, and records the numbers. Here it skips with ALSA's "The
  requested audio device is not available". Run once by hand on the
  null output, it measured 1.99992 to 1.99999 s over 2 s and a worst gap
  of 1.009 buffers in three runs.

Limits:

- A file whose AAC used perceptual noise substitution decodes those
  bands differently after a seek than from the start, at their noise
  floor; the 1e-6 seek equality is shown on clips without it.
- Matroska audio is placed within a millisecond of where the MP4 puts
  it, and, with no count of AAC's padding, may end up to a frame later;
  a frame within a tick of its packet's end keeps that much padding.
- The output's format is fixed when it opens. A new default device that
  can't play that rate and channel count isn't used, and the clock stays
  on the system clock, silent, until one can or the file is opened
  again.
- The latency is what the host reports; nothing here measures sound
  against a microphone. The A/V offset setting (slice 8) covers the
  rest, and H2's `gui_smoke` measures |A/V| on the sync clip.
- On this box (no audio device) the cpal stream, `audio-out`'s loop,
  the error handling and the retry are only built, not run. On odin the
  device test has run (at 855bb54, PulseAudio's protocol to PipeWire,
  f32 at 48 kHz, 1024-frame buffers, on Bluetooth and on HDMI); losing
  the device, the retry and the stall rule have still only run on the
  fake device.
- Ambisonic audio is a basic stereo decode, not steered by the view
  (M6 adds binaural).

Revisit if: H2's `audio_output_device_plays` fails on a machine's
PulseAudio or PipeWire, or `gui_smoke`'s |A/V| p95 reaches 20 ms on the
sync clip; a camera's AAC uses noise substitution and its seeks sound
different; someone needs to choose the output device; or cpal changes
what `DeviceChanged` means.

## D36. The GUI's dependencies, features and Wayland gaps

*2026-10-30, M1 slice 7. The M1 plan's D34 (sections 7 and 11), as
built. Updates D21 and D22, and records Pat's answer on the fonts.*

What:

- **The crates** (D7): eframe, egui and egui-wgpu `=0.37.0`, egui_tiles
  `=0.18.0`, winit 0.30.13, and egui_kittest `=0.37.0` for the tests
  (D22's rows). eframe has no default features: `wgpu_no_default_features`
  (Vulkan only, as render's wgpu), `wayland`, `x11`, `default_fonts`,
  `persistence` (the layout and settings) and `clipboard` (the notices'
  Copy). winit is named to turn `wayland-dlopen` back on, which
  eframe without its defaults drops, so libwayland is loaded at run time
  as libxkbcommon is; from slice 8 the smoke run also reads the
  monitor's refresh rate through it. image (PNG only, D22) is the app's
  from slice 8 too, for the smoke run's screenshot.
- **Not used:** eframe's `accesskit` (zbus 5 and RUSTSEC-2026-0370 to
  -0372; Pat's M1 answer is no screen reader until accesskit is on a
  maintained zbus), `links` (it opens a browser), `system_fonts` and
  `glow`; winit's `wayland-csd-adwaita` (RUSTSEC-2026-0192 through
  ttf-parser); `rfd` (zbus through its portal, or GTK 3), so the Files
  pane stands in for a file dialog. egui still depends on the `accesskit`
  crate itself, the tree's data types, which bring no zbus.
- **deny.toml.** `[[bans.features]]` entries keep eframe's `accesskit`
  and `links`, winit's `wayland-csd-adwaita` and egui_kittest's `eframe`
  (which turns eframe's accesskit on) from coming back (D21). The graph
  is Linux's only (`[graph] targets`, x86_64 and aarch64): arboard, the
  clipboard, turns on image's `bmp` and `tiff` for its Windows and macOS
  clipboards, which Linux never builds, and image's PNG-only allow list
  (D22) holds for Linux. Advisories pass with no ignores.
- **Fonts.** egui's default fonts in `epaint_default_fonts` are
  Ubuntu-Light, under the Ubuntu Font Licence 1.0, Hack, under MIT and
  the Bitstream Vera licence (its `fonts/Hack-Regular.txt`), and
  `egui-icons.ttf`, a subset of emoji-icon-font under MIT. OFL-1.1
  covers only NotoEmoji, built only with the crate's
  `monochrome_emoji_fonts` feature, which nothing turns on; the crate
  declares all three licences, hence the exception. (*Corrected
  2026-11-11 in the review-fix slice:* this said Ubuntu-Light and Hack
  were OFL-1.1 and Ubuntu-font-1.0; `deny.toml`'s comment says the
  same as here.) *Pat decided
  on 2026-10-24:* keep them, with a license exception in `deny.toml` for
  that crate only. Their licences allow the fonts to be embedded in a
  GPL program. They have no emoji or arrows: a missing glyph is drawn
  as a box (and fails a kittest), so the UI's buttons and the keys' help
  are words ("Play", "Prev", "Dismiss").
- **The device.** eframe takes render's own device through
  `WgpuSetup::Existing` (D31), made by `Gpu::for_window` before the
  window, with `multisampling: 0` and `depth_buffer: 0` so that egui's
  pass has one sample and no depth, as the viewer's pipelines do.
- **The viewer's callback** (plan section 7.3, adjusted):
  - The rect is rounded inward to whole physical pixels and inset by one
    pixel on each side (`viewer::pixel_rect`). At 1.25 pixels a point the
    tiles' separator, antialiased, drew over the viewer's last column;
    inside the inset, every pixel is the projection's alone.
  - Whether to project again is a `DrawKey` (the slot, the frame in it,
    the view and the filter) that `prepare` compares with the last one
    projected, not a `redraw` flag set in `ui()`: a flag cleared by a
    pass that was never rendered would have lost its redraw. A resize
    projects again too.
  - A projection counts as drawn only once `paint` ran after it (an
    atomic flag in `ViewerResources`). egui-wgpu records `prepare`'s
    commands before it acquires the window's surface, and drops them
    when the acquire fails (Outdated, Lost, Timeout, Occluded); the next
    pass, with the same key, would otherwise only encode a target that
    was never drawn, or was drawn at the old size.
  - `prepare` records with `Projector::record_unchecked` and makes the
    target with `LinearTarget::new_unchecked`: no `Gpu::check`, which
    polls the device on the UI thread and takes the shared error slot
    that the upload thread watches (D31). The upload thread reports a
    lost device (`GpuFailed`); both filters' pipelines are built with
    the resources, before the first frame.
  - `SpherecutApp::logic` takes the player's events, the doctor's
    result and the jobs, and picks the frames to show (`present`).
    eframe calls it before each `ui`, and alone while the window is
    minimized or occluded, when it runs no egui pass: the presenter
    moves the cache's playhead and ends the clip, so playback goes on
    hidden. `ui` runs `logic` itself when nothing ran it first, so
    kittest, which calls only `ui`, runs all of it.
  - Jobs keep their threads' handles. One given up (a listing for a
    folder left since, a probe for a file closed since, any at exit) is
    kept in `jobs::Threads`, and `run` joins them after the event loop
    with 3 s, beside the player's 2 s, so that none is inside a driver
    or FFmpeg while the process's exit tears those down. One still
    running then is left, and logged.
  - Notices of the machine (the doctor's, the CPU adapter's, a failed
    GPU, no audio device, a slot the GPU dropped) outlive a file, and a
    dismissed one stays dismissed when the next file raises it again.
    `open` takes the last file's pending events before it forgets that
    file's notices. A worker that checked its open was current just
    before the next open can still send one event after it, which then
    lands on the next file: the events carry no open (a playback
    change, if it ever shows).
- **The UI thread never blocks** (D34). `crates/app/clippy.toml`
  repeats the workspace's (a crate's file replaces it) and bans std's
  and egui's (epaint's) lock, read and write, the condvar waits,
  `Receiver::recv`, `JoinHandle::join`, `thread::sleep`, the blocking
  `fs` reads, `wgpu::Device::poll`, `pollster::block_on` and the
  player's `join`. The startup write into egui-wgpu's callback
  resources, the directory listing on its worker, the joins after the
  event loop and the tests' pacing say why with `#[expect]`. Jobs on
  workers (the doctor, the listing, the Info pane's probe) come back
  through a channel the UI only `try_recv`s.
- **Recorded limits of winit 0.30.13:** no touchpad pinch on Wayland or
  X11 (two-finger scroll and Ctrl+scroll zoom instead), and no file drop
  on Wayland (the command line and the Files pane open files). GNOME
  draws sctk's plain frame, as `wayland-csd-adwaita` stays off. Without
  `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` or `DISPLAY` (winit's own rule)
  the GUI exits 3 with `no_display` (D27).

Why: this graph passes advisories with no ignores. accesskit brings
zbus's three unmaintained-crate advisories, and csd-adwaita brings
ttf-parser's. The cost is no screen reader in M1 and a plain GNOME
frame, both revisited when upstream moves. Bundled fonts were a licence
question, which the prompt makes Pat's. Comparing what was drawn,
rather than remembering a flag, can't lose a frame however eframe
schedules its passes.

Tested: the kittest suite on lavapipe (`crates/app/tests`, 16 tests):
the viewer is `render_still` byte for byte at 1, 1.25, 1.5 and 2 pixels
a point; an unchanged frame and view only encode, and a resize projects
once; a projection never painted is projected again, by `prepare` and
`paint` called as egui-wgpu calls them; `logic` alone presents frame
after frame and ends the clip, which nothing ends without it; a resize
sweep from 1×1 to 3840×2160 never panics; GUI `never_blocks` (D34); the
panes and notices, a dismissed machine notice kept across an open. Unit
tests: a job given up leaves its thread until it ends, and the exit's
join takes the threads that end by its deadline and names the rest. `cargo deny check` passes
with the font exception the only licence exception added.

Revisit if: accesskit moves to a maintained zbus (screen readers),
winit gains Wayland pointer gestures or file drop, egui_dock is
published for this egui (floating panels, D7), or GNOME's frame looks
wrong in H2's screenshots.

## D37. Hardware testing in M1

*2026-10-29, M1 slice 5, from the M1 plan's D35 (section 15); finished
2026-10-30 in slice 8. Slice 5 landed the headless part, for H1; slice 8
added the GUI smoke run and its session discovery, for H2. Updates D19
and D20.*

What:

- **Tier 1 on the hardware machine.** After the Tier 2 tests,
  `cargo xtask hw-test` runs `cargo test --workspace --all-targets` in
  the debug build, as `cargo xtask check` does, and reports every
  failure with its output in "Tier 1 on this machine". A failing test,
  a Tier 1 test that skips, a binary that dies, or a run that fails with
  no test binary to blame fails hw-test. `--no-tier1` leaves it out.
  Tier 1's tests of a machine without Vulkan Video see only lavapipe
  there: frame's `--decoder vulkan` row runs with the Vulkan loader
  shown lavapipe's ICD alone, and the engine's `Auto` test hands FFmpeg
  lavapipe's device by name. On odin they took the RX 7600, which
  decodes H.264, and would have failed every run; a render node that
  matches no GPU wouldn't do, since the first GPU listed is taken then
  (D38). xtask's own machine tests give each fixture tree a directory
  of its own, since two that shared one raced under libtest.
- **Prerequisites** gain rustc 1.95 or newer (it blocks the build), a
  lavapipe ICD (`mesa-vulkan-drivers` on Fedora, `vulkan-swrast` on
  Arch; the Tier 1 render and playback tests need it) and the ALSA
  headers (`alsa-lib-devel`, `alsa-lib`; audio from slice 6, not the
  build yet). strace was already one (D24).
- **The machine, read only** (`xtask/src/machine.rs`):
  - "Power profile": power-profiles-daemon's profile
    (`powerprofilesctl get`), ACPI's `platform_profile` and its
    choices, cpu0's frequency driver, governor and energy preference,
    and each amdgpu card's `power_dpm_force_performance_level` and the
    active mode of `pp_power_profile_mode`. Each says "not available"
    and why when it can't be read. Read once, before the build.
  - "Render nodes": every `renderD<n>` with its PCI slot, vendor,
    device, driver, and whether it opens for reading and writing.
- **The perf clips** (`xtask/src/perf_clips.rs`, synth's
  `media::perf_clips`): synth's moving grid with seeded noise on every
  frame, 20 s at 30 fps, coded by libx265 in open GOPs of 30 with three
  B-frames at an average bitrate (one-pass ABR, synth's
  `Spec::bitrate_kbps`):
  - `hevc8-5k7-30fps-noisy-20s.mp4` and `hevc10-5k7-30fps-noisy-20s.mp4`,
    5760×2880 at 100 Mbps;
  - `hevc8-8k-30fps-noisy-20s.mp4`, 7680×3840 at 120 Mbps (the X5's 8K30
    is two 3840² streams at about 125 Mbps in all).
  - They are made once into `<target>/hw-media/` and kept across runs.
    Each carries the spec it was made from in `<file>.spec`, and is made
    again when synth's spec changes. A clip is written in `.partial/`
    and moved into place whole. The Tier 2 tests find them through
    `SPHERECUT_PERF_MEDIA` (`tier2::require_perf_clip`, which skips while
    it is unset, as with `--quick`, or a clip is missing).
  - "Perf clips" gives each clip's size, bitrate, whether it was cached
    or made (and in how long), and its software decode rate from
    `bench_perf_clips_software_decode`, flagged **too easy** above
    150 fps. A clip that can't be made fails hw-test, with why.
- **The pass rules** for "5.7K30 stitched equirect plays in real time"
  (plan section 12.3) are the playback benchmarks' gate (D34): on the
  hardware kind `Auto` picks, no drop and no decode-drop after the first
  second of 60 s, and every unthrottled second decoding at least
  1.2 × 29.97 frames. A skip is never a pass. *Updated by D42:* on the
  path the app plays by default, zero copy where `Auto` picks Vulkan
  Video and the device can be shared.
- **Benchmarks** (D20): the playback benchmarks record one run's seconds
  as one row, named "… per second", whose runs are the seconds and whose
  range is the slowest and the fastest second. The report says so.
- **`--list`** prints the Tier 2 tests, as the report names them, from a
  debug build, and stops.
- **Requests** are batched: H1 (headless, after slice 5, from any
  terminal), H2 (the GUI, after slice 8, from a terminal inside the
  desktop) and H3 (the final commit), with the lists in plan section
  12.3.

- **The GUI smoke run** (slice 8). The Tier 2 test `gui_smoke`
  (`crates/cli/tests/tier2_gui.rs`) runs `spherecut --smoke <clip>
  --smoke-seconds 20 --smoke-out <json> --smoke-screenshot <png>`
  (D40) on the noisy 5.7K 8- and 10-bit perf clips, a seam clip
  (synth's seam pattern, 3840×1920 HEVC, 10 s), the sync clip
  (`sync-flash-beep`), each stitched sample (probe's
  `EquirectTagged`) and the largest X5 raw file with two lenses (its
  raw view). A clip that isn't there is listed as not run, with why.
  - **The session** (`tier2::require_graphical_session`):
    `WAYLAND_DISPLAY` when set; otherwise, from a TTY, the single
    `wayland-*` socket the user owns in `XDG_RUNTIME_DIR` (or
    `/run/user/<uid>`, which then goes to the child too), set for the
    child only; otherwise `DISPLAY`; otherwise TIER2-SKIP: "no graphical
    session: run from a terminal inside GNOME or Hyprland, or leave the
    desktop unlocked and on screen". Two sockets aren't guessed between:
    the skip names them.
  - **A run fails** when the process fails or its document isn't `ok`;
    when under 90% of the UI frames expected were presented (the
    monitor's refresh rate, from winit, × the seconds played), which
    means the compositor didn't draw (a locked session, or one on
    another VT: eframe then runs only `logic`, every 250 ms), and then
    nothing else is judged; at over 0.1% of the frames dropped; at UI
    p99 over 1.5× the refresh period; at |A/V| p95 of 20 ms or more on
    the sync clip; or when an HEVC stream decodes in software where
    doctor's check (run in the test) says VA-API decodes its profile.
  - **The report** (`xtask/src/gui_report.rs`): the test leaves each
    run's document and screenshot, and `gui-smoke.json` with the runs
    and their verdicts, in `SPHERECUT_GUI_OUT` (`<target>/hw-gui`,
    cleared before each run). "GUI smoke run" gives a row a run (the
    verdict, presented share, UI p50 and p99, the refresh rate, shown,
    dropped and decode-dropped, the decoder, A/V, audio), then for each
    the adapter, surface format, scale, window and stage times, and its
    screenshot, copied beside the report as `<report>-gui-<n>.png`
    (`hw-reports/<host>-<commit>-gui-<n>.png`).
- **The environment** gains the GUI's display as `gui_smoke` finds it
  (set or discovered, and the variables), the audio server (`pactl
  info`'s server name), GNOME mutter's experimental features
  (`gsettings`), and Hyprland's version, with `pactl info`, `hyprctl
  version` and `hyprctl monitors` in the raw environment.

Why:

- Synthetic grid content decoded at 330 fps in software, so it proved
  nothing about camera footage; the noise and a camera's bitrate make
  the decoder do a camera's work, and the "too easy" flag says when it
  doesn't.
- A per-second minimum catches the VA-API dips (1.17× to 2.41× real
  time on huginn) that a mean hides, and the power settings say whether
  two runs had the machine set the same way.
- FFmpeg 8.1.3 and Mesa 26 behave differently from this box's 6.1.1 and
  25.2.8, so Tier 1 has to run where they are.
- An average bitrate rather than a CRF: at a CRF the noise sets the
  bitrate (about 200 Mbps at CRF 18), and the plan asks for a camera's.
- A stamp of the whole spec, not a version number, so that no change to
  synth's spec can leave an old clip in use.

Tested:

- `xtask/src/machine.rs`: the power settings from a fixture sysfs tree
  of a desktop (an amdgpu card, an Intel iGPU, a connector), and a bare
  one that says "not available" for each; amdgpu's active power profile
  in the old and the new layout; render nodes in order with their
  devices, one that opens and one with no node; lavapipe's ICD where
  the loader looks; rustc's version, and that `MIN_RUST` is the
  workspace's `rust-version`.
- `xtask/src/perf_clips.rs`: two tiny clips are made, then cached; a
  changed spec, or a clip without its stamp, is made again; a clip that
  can't be made says why and leaves nothing behind.
- `hw_test`: Tier 1 from real cargo output, on the scratch workspace
  whose binaries die after their summary or before a result, under
  three sets of user terminal settings; a Tier 1 test that skips has
  failed; a build failure and a cargo failure with no failing binary are
  problems; the perf clips' rows with their bitrate, the "too easy"
  flag and a clip not made; `SPHERECUT_PERF_MEDIA` is set only when
  hw-test makes the clips (not with `--quick`), and its path reaches
  the tests unchanged, as the samples' does.
- synth: an average bitrate is what x264 and x265 make, within 30%, at
  500 and 4000 kbps (`a_noisy_clip_comes_out_at_the_bitrate_asked_for`).
- `cargo xtask hw-test --list` lists the six playback benchmarks among
  31 Tier 2 tests.
- `cargo xtask hw-test --quick --samples …` here, end to end: the
  first run's Tier 1 failed xtask's
  `reads_real_cargo_output_whatever_the_users_terminal_settings`, whose
  control (a user's `[term]` config changes cargo's output when left
  alone) inherited hw-test's `PLAIN_OUTPUT`, which beats the config.
  Its assertion printed the scratch workspace's cargo output, which the
  report then read as 8 binaries of the run's own that "did not
  finish". The control now runs cargo with those variables unset, and
  the test quotes the output it prints;
  `another_cargo_runs_output_in_a_failure_stays_the_failures_when_quoted`
  reads such a failure both ways. The second run passed: Tier 1 589
  passed in 43 binaries, Tier 2 2 passed and 19 skipped, and the
  report has every new section.
- A real perf clip, on this box's 4 CPUs and FFmpeg 6.1 (libx265 3.5):
  hw-test made `hevc8-5k7-30fps-noisy-20s.mp4` in 26 min 52 s, 254 MB
  at 101.6 Mbit/s (HEVC Main, 600 frames, 20.0 s), and software decoded
  it at 27.1 fps (`bench_perf_clips_software_decode`, the median of 3,
  27.06 to 27.19): far from too easy, where the plan's easy grid clip
  decoded at 330 fps and the X5's own 5.7K60 at about 58. The run was stopped there, so the 10-bit and 8K clips were
  not made here; the bench then measured the clip there was and
  recorded the other two as not measured, with the reason.

- Slice 8: the session rule with real sockets in a scratch runtime
  directory (set first, empty as unset, a lock file and a plain file
  aren't sockets, another user's isn't ours, two are named, not
  guessed); each gate on documents made to fail it
  (`the_gates_fail_what_they_say`), the hidden session saying only that;
  the report's section from a fixture run, with the screenshot copied
  and named, and without a summary. Here, with no desktop,
  `SPHERECUT_TIER2=1 cargo test -p spherecut-cli --test tier2_gui --
  --ignored` skips with the reason, and `hw-test --list` lists
  `tier2_gui::gui_smoke` among 39 Tier 2 tests.

Revisit if: H1's perf clips decode in software above 150 fps on either
machine (more noise, or a higher bitrate); x265 can't hold 100 Mbps on
a build Pat uses; the Tier 1 run on a hardware machine takes so long
that `--no-tier1` becomes the habit; or H2's `gui_smoke` fails a
session that was on screen (winit reporting the wrong refresh rate, or
a compositor that paces a visible window below it).

*Updated 2026-11-12 (review-fix slice):* CI (D78) runs Tier 1 on
GitHub's runner, on lavapipe, and that doesn't replace Tier 1 on odin's
RADV: the Vulkan driver, the render node and the decoders the tests
find there differ (D38). So odin's hw-test at a slice's end keeps Tier
1 on (no `--no-tier1`), and a Tier 1 failure there still fails the run.

## D38. Vulkan Video is tested on VA-API's GPU, and skips in FFmpeg's words

*2026-10-24, M1. Pat approved Vulkan Video HEVC in odin's hardware run
(the stack review's third change; PLAN M1's hardware criterion).
Extends D14. D27 to D37 are kept for the M1 plan's decisions
(`docs/design/m1-plan.md`, section 0), so this one is D38.*

How FFmpeg picks the device: `av_hwdevice_ctx_create` for Vulkan with
no device string takes physical device 0 of its own Vulkan instance
(`find_device` in `libavutil/hwcontext_vulkan.c`, the same in 6.1.1 and
8.1.3). A number picks that index, other text the first device whose
name contains it. Derived from a VA-API device it matches the PCI device
ID (8.1 with libva 1.15 and up) or only AMD's vendor ID (6.1); derived
from a DRM device it compares the `st_dev` of the node's `fstat`, which
is the device of `/dev` itself, not the node's `st_rdev`. The order of
the list comes from the Vulkan loader and its layers. Current Linux
loaders list discrete GPUs, then integrated, virtual, other and CPU
devices, then by PCI address (`loader_linux.c`). Mesa's device-select
layer (in `mesa-vulkan-drivers`) then moves its default to the front:
one named by `MESA_VK_DEVICE_SELECT` or `DRI_PRIME`, else the GPU the
Wayland compositor or X server uses, else the boot VGA device, else the
first that isn't a CPU. So FFmpeg's default is a GPU whenever one
works, but with two GPUs it is the one that runs the desktop (over SSH,
the boot VGA device), which need not be the one behind VA-API's
`renderD128`. odin has an RX 7600 and may have an integrated GPU too.
llvmpipe comes first only when no GPU driver works, or with a loader too
old to sort and no device-select layer.

So `decode::open_vulkan_device(render_node)` lists FFmpeg's devices,
with their DRM nodes from `VK_EXT_physical_device_drm`, and opens the
one behind the render node, else the first that isn't a CPU, else
FFmpeg's default. It opens that one by index and checks that FFmpeg then
runs on it (an error if not, never a silent other device), and says
which device it is and why (`VulkanChoice`, whose `Display` names the
device, its type and driver, and FFmpeg's default when that was another
one). The Tier 2 Vulkan tests and benchmarks use it with
`tier2::render_node()` (`SPHERECUT_RENDER_NODE`, default
`/dev/dri/renderD128`, when present) and skip when the device runs on
the CPU, naming it. They no longer need the render node itself.

When the driver can't decode a format (`HwUnsupported`), a test skips
with the device and the lines FFmpeg logged while it tried, such as
huginn's "Device does not support decoding hevc!". They are caught with
`capture_hw_decode_log`, which also keeps the few lines FFmpeg's Vulkan
decoder logs at "verbose" about a stream it turns down: "Unable to
initialize video session: hevc profile "Main 10" not supported!" for a
profile or pixel format the driver lacks, and, since a stream too big or
of too high a level is refused without a word, the limits it checked
("Maximum level: 153 (stream 186)", "Width: from 64 to 4096"). The skip
also gives the stream's size and level. Any other error fails it,
including FFmpeg failing to open the GPU chosen. The samples test
groups refused streams by format and reason, fails on any mismatch or
other error, and otherwise skips if any stream was refused. A
benchmark's Vulkan Video row is measured only when the file's first
frames decode on the device, through `bench::try_measure`, which records
nothing when a run fails. Otherwise `bench::not_measured` leaves a note
with the reason, which the hw-test report lists under its benchmark
table, so a missing Vulkan path never fails a VA-API benchmark. Another
note names the device the Vulkan rows ran on.

Doctor still checks FFmpeg's default Vulkan device and names it (its
JSON marks it `used_by_ffmpeg`), so on a machine with two GPUs its
Vulkan lines can be about another GPU than the tests'.

Fedora's Mesa: its Vulkan drivers are built without H.264 and HEVC,
like its VA-API driver. RADV then lacks `VK_KHR_video_decode_h264` and
`_h265`, which is what "Device does not support decoding hevc!" means
(`vulkan_decode.c`), while AV1 decodes, so video decode itself is on and
`RADV_PERFTEST=video_decode` changes nothing. RPM Fusion's
`mesa-vulkan-drivers-freeworld` (built with `video-codecs=h264dec,
h265dec,...`, and conflicting with `mesa-vulkan-drivers`) has them. So
on Fedora's stock Mesa, odin's Vulkan H.264 and HEVC checks skip as
huginn's did. Doctor's fix for a Mesa GPU on Fedora that can't decode
H.264 or HEVC with Vulkan Video is now that package, as for VA-API;
whether odin's run swaps it in first is Pat's call.

Why: odin's discrete RDNA3 is the first chance to compare Vulkan Video
HEVC with VA-API (with the freeworld driver; huginn's stock Vulkan
driver has no HEVC). On FFmpeg's default device, odin's run could
have measured the integrated GPU, or skipped as if Vulkan Video were
missing when only the device was wrong; and the old skip said only that
the driver doesn't support the format, not FFmpeg's reason.

Revisit if: doctor or the app should decode on the same device (the app
will, once it decodes on Vulkan), or FFmpeg changes how it picks one.

*Updated 2026-11-11 (review-fix slice):* where FFmpeg can't open a
Vulkan device at all, doctor's Fedora fix installed `mesa-vulkan-drivers`
whatever was there (F133). With `mesa-vulkan-drivers-freeworld`
installed, which conflicts with it, the fix is now `sudo dnf install
vulkan-loader`, keeping that driver, and `VK_LOADER_DEBUG=error,warn
vulkaninfo --summary`, which shows why no Vulkan device opens, as the
fix for a Vulkan that runs only on the CPU already asks. Where no GPU is
visible, the pass-through line still comes first.

## D39. `frame --decoder auto` tries VA-API on the rendering GPU, then software

*2026-10-24, M1 slice 4. The order the M1 plan's section 5 gives (step
6), with the node from wgpu's adapter (section 3.5). D27 to D37 are
kept for the plan's decisions and D38 is taken, so this one is D39.
Updates D30.*

What `--decoder` does in `spherecut frame`:

- **The render node** is `--render-node` when given, else the node of
  the GPU that renders: `media::hw::render_node` with the adapter's
  PCI bus id, vendor and device from wgpu's `AdapterInfo` (D30's
  lookup: bus id, then the two ids, then `/dev/dri/renderD128`). A CPU
  adapter (lavapipe) and `--reference` give no ids, so the default node.
- **`auto`**, the default, decodes on VA-API on that node with
  `Fallback::Software` (D30): a device that can't be opened, turns the
  stream down or fails on a frame hands over to software, and the
  result says so in `decode.fallback` (`from`, `code`: `hw_unavailable`,
  `hw_unsupported` or `hw_failed`, and `reason`). When the node doesn't
  exist, `auto` doesn't ask FFmpeg at all: it decodes in software with
  the fallback `hw_unavailable`, "no VA-API device: no render node at
  <path>", so a machine without a GPU never shows an FFmpeg error for
  it. `auto` never picks Vulkan Video.
- **`vaapi` and `vulkan`** decode on that device with `Fallback::Fail`,
  and its error is the run's, exit 3 (D27). `vulkan` opens the Vulkan
  device behind the node through `open_vulkan_device` (D38), and refuses
  one that runs on the CPU, as lavapipe does, with `hw_unavailable`.
- **`software`** decodes in software, with no fallback to report.

The fallback is not one of the document's `warnings`, though D30 had
"frame's stderr note and JSON warning": it is part of the result, where
an agent reads which path a frame took (amendment 2 asks for that), and
the frame is the same either way, since software and VA-API decode
H.264 and HEVC bit for bit alike (D30's Tier 2 checks). On a machine
without VA-API every run would otherwise carry the same warning. A
device that was tried and failed is also on stderr, as the backend's
`tracing::warn!` ("decoding in software instead of with VA-API:
<reason>"), and the text line names the fallback: "decoded in software
(VA-API: no VA-API device: no render node at /dev/dri/renderD128)".

Why this order: VA-API is the hardware path Spherecut relies on (D3,
D30), and decodes H.264 and HEVC on both of Pat's machines bit for bit
like software; Vulkan Video is optional (D38), and huginn's stock RADV
can't decode either. One frame costs one download, so the copy that
makes VA-API slower than Vulkan Video on odin's discrete GPU (amendment
9) doesn't matter here. The node comes from the GPU that renders, so
that on a machine with two GPUs the frame is decoded and rendered on
the same one. The Tier 2 `vaapi_render_matches_software`
(`crates/cli/tests/tier2_frame.rs`) runs `auto` with no `--render-node`
(unless `SPHERECUT_RENDER_NODE` names one) and checks that it decoded
on VA-API with no fallback, on a node frame's info log says it found
from the adapter's PCI bus id or ids, not the default. That shows the
lookup ran on the rendering adapter's ids; the result doesn't name the
node, so no test checks that it is the same GPU beyond `media::hw`'s
own tests of the lookup on fake sysfs trees.

Tested: `crates/cli/tests/frame.rs` (`--decoder vaapi --render-node
/nonexistent` and `--decoder vulkan` on lavapipe, the Vulkan loader
shown lavapipe's ICD alone, are `hw_unavailable`, exit 3, with nothing
written) and `crates/cli/tests/contract.rs` (the
same for exit 3's document); every other run of those tests is `auto`
with the no-node fallback, and the envelope test checks the
`decode` it reports.
`vaapi_render_matches_software` asserts the hardware path with no
fallback, for `vaapi` and for `auto`, and `vulkan_render_matches_software`
skips, with FFmpeg's lines, where the driver turns a clip down (D38).
`auto`'s fallback after a device that turns the stream down
(`hw_unsupported`) or fails on a frame (`hw_failed`) has no test of
frame's in any tier yet: Tier 1 has no device, and the Tier 2 tests
expect the device to decode. The backend's fallback itself is tested
with injected faults (`crates/synth/tests/fallback.rs`, D30).

Revisit if: slice 5 picks the hardware kind from doctor's checks for
playback (amendment 9); `auto` should then use the same choice, so that
it takes Vulkan Video where doctor shows that it works and VA-API
doesn't.

*Slice 5 does (D34): the player's `Auto` picks from doctor's checks.
When both kinds decode the format it takes Vulkan Video on a discrete
GPU and VA-API on any other, and when only one does, that one. `frame
--decoder auto` keeps VA-API, then software. Its choice from doctor's checks would mean running doctor
(every device and decode check, and the encode checks) in each `frame`
run, which costs more than the one frame it decodes. Where only
Vulkan Video decodes, `frame` still gives the frame, decoded in
software. Revisit when the checks are kept where `frame` can read them
(the GUI's Settings), or when a frame on such a machine is too slow.*

## D40. The overlay, the settings, the raw view and the smoke run

*2026-10-30, M1 slice 8. The M1 plan's sections 7.1, 7.8, 8.2, 10 and
12 (item 5), as built. The plan gives them no entry of their own; this
one records the choices it left open. Updates D34, D35 and D36.*

What:

- **One source of numbers** (D34). The overlay, the smoke run and the
  benchmarks read the same `PerfStats`. Slice 8 adds the counters
  `projected` and `encoded_only` (the viewer's draws), the projection's
  CPU and GPU time (`render_cpu`, `render_gpu`), and `MemoryStats`,
  which the upload thread reads once a second: `VmRSS` from
  `/proc/self/status`, minor faults from `/proc/self/stat` (and a rate
  from the reading before), and wgpu's allocator report.
- **The overlay** (F3, plan section 10) is monospace labels in an
  `egui::Area` over the viewer, so a screen reader would read them
  (D36's accesskit tree) and kittest queries them, with sparklines of
  the last samples. Rates (frames decoded, the draws that only encoded)
  are over the last second of UI frames, from the counters each frame
  read; the A/V offset's median and p95 of its size are over the last
  second's samples. The projection's GPU time is `GpuTimers`', read a
  frame or two late and never waited for; on lavapipe it says "(CPU
  timing)", and without `TIMESTAMP_QUERY_INSIDE_ENCODERS` "n/a".
- **Settings** (plan sections 7.1 and 8.2) are a `Settings` in eframe's
  storage beside the tiles, serde with `#[serde(default)]` so a copy
  from an older version loads, and `sanitized()` brings each value into
  the window's range (cache 256 MiB to 64 GiB or automatic, slots 2 to
  6, A/V offset ±500 ms). A change goes to the player at once
  (`set_config`): the cache's budget and the slot count as the upload
  thread reaches them, the A/V offset from the next frame, the decoder
  for the files opened after. `--cache-mb` and
  `SPHERECUT_FRAME_CACHE_MIB` win over the setting (`CacheBudget::choose`
  says which), and the window then greys the field out with "set by …".
- **The raw view** (plan section 7.8). A source that isn't equirect, or
  a camera's raw file whose lenses are separate video streams, is shown
  flat, a column a stream, by render's flat pass (`fs_flat`: the
  picture's own texels with the clamp sampler, as `render_still`'s
  `StillOptions.flat` renders them, checked against
  `reference::render_flat`). Each column has its own `LinearTarget`,
  sized by `viewer::raw_place`, painted under a scissor of its own,
  since the encode pass blacks out the rest of its viewport. The look
  drag is off. `Player::open_streams` needs the streams' indices up
  front, which only a probe gives, so the file opens on its best
  stream, and when the Info pane's probe finds two or more video
  streams of one size (cover art aside) the app opens it again with all
  of them and raises a `Lenses` notice.
- **The smoke run** (`spherecut --smoke`, plan section 12 item 5,
  `docs/cli-json.md`). `smoke::SmokeDriver` rides the app's passes: it
  counts every pass in `logic` and the UI's in `ui`, starts playing at
  the first frame shown, and at the end builds a `spherecut.smoke/1`
  document in the CLI's envelope.
  - The stages' percentiles are over the whole run, not the rings' last
    256 samples: each pass takes the samples recorded since the one
    before (`PerfStats::samples_after`), and counts as `missed` those a
    ring's worth too late to read.
  - The UI frames expected are the monitor's refresh rate (winit's
    `refresh_rate_millihertz`, read each pass) times the seconds played,
    or the passes when winit doesn't know the rate (kittest); a hidden
    window runs passes without the UI, so its `presented` share falls.
  - The screenshot is `ctx.request_screenshot`'s, kept to 960 pixels
    wide with a triangle filter. It and the document are written on a
    worker through `TempFile` (whole, or the file as it was), so the UI
    thread never waits on the disk.
  - The run uses the default settings with the overlay on, and neither
    reads nor writes the stored settings, the layout or the window's
    place (`persist_window` off). Its failures exit by their codes: the
    player's (`not_found`, ...), `timed_out` (a new code: no frame within
    60 s), `cancelled` (the window closed before the end), `io_error`
    and `internal`.
  - *(Slice 9.)* A watchdog thread (`SmokeDriver::watch`, run.rs starts
    it) ends a run whose window has had no UI pass for 15 s
    (`smoke::STALL`): it writes a `timed_out` document saying how long
    after the window opened, in which phase, and whether eframe's logic
    still ran, then calls `std::process::exit(1)`. The driver beats it
    from `ui` and `logic`; once the document is being written, or the
    window is closing, it writes nothing and exits 1 only if the process
    is still there 15 s later. hw-test's `gui_smoke` runs nothing while
    logind's `LockedHint` says the session is locked
    (`tier2::session_locked`), fails at once when it is at the start,
    and says on a failed run whether the screen had locked by its end.
  - *(Slice 9, from M1's review.)* The A/V offset (`Stage::AvOffset`,
    the overlay's A/V line, the document's `av`) is how far the clock a
    present is for lies from the shown frame's interval, from its time
    for its duration: 0 inside it, positive past its end (late),
    negative before its start. It was the clock's time less the frame's,
    which showing each frame for its interval keeps between 0 and a
    frame (half a frame's median, 30 ms at p95 at 29.97 fps), so the
    sync clip's 20 ms gate could never pass and nothing out of sync
    showed. `gui_smoke`'s decoder gate fails an HEVC stream that decodes
    in software where doctor says VA-API decodes its profile; it failed
    any but VA-API, Vulkan Video included, which `Auto` picks on a
    discrete GPU such as odin's. The smoke run starts once the Info
    pane's probe has ended, so a camera's lenses have opened together,
    and that reopen goes on from where the file was, playing or paused,
    where it went back to its first frame, paused.
  - *(Slice 9, after odin's GUI rerun.)* A window drawn but slow is no
    longer read as one the compositor didn't draw: `gui_smoke` says the
    compositor only when the passes eframe ran without the UI make up
    half the UI frames missing, and otherwise that the UI was slow,
    judging the rest too. The document's `ui.work` is eframe's count of
    each UI pass's own work (`IntegrationInfo::cpu_usage`: without the
    surface acquire, the submit and the present), and its `settled`
    part counts presented, the UI's intervals and the frames after the
    run's first second, while the cache fills, as the playback benches
    do; `gui_smoke` judges `settled`. The player knows whether what it
    presents is painted (`Player::set_painted`, from the viewport's
    visibility as eframe decides it), and frames passed over while it
    isn't are not dropped (plan section 10).

Why: hw-test's report, the overlay and `docs/perf.md` have to agree,
which one set of counters gives. The watchdog came from H2 on odin
(2026-10-30): the screen had locked after 2.5 hours idle, every smoke
run's window got no UI pass, so neither the 60 s first-frame limit nor
the run's end, both checked in UI passes, ever came, and `gui_smoke`
killed each run after 120 s with no document. The slow-UI gate came
from the rerun with the screen unlocked (45267d1): the 5.7K 10-bit and
X5 runs presented 69% and 75% of their frames with the windows drawn,
the UI at about 30 Hz, and the gate blamed the compositor. The UI
thread may be stuck in presenting, where no timer of its own can fire,
so the watchdog is a thread of its own and exits the process rather than ask
the window to close; `std::process::exit` over `libc::_exit` keeps the
app free of unsafe code, at the risk of an exit handler that waits on
the stuck thread, which `gui_smoke`'s 120 s kill still covers, the
document already written. A ring's percentiles would describe the
last four seconds of a 20 s run, which is how a hitch at the start goes
unseen. A refresh rate from the compositor is the only way to tell a
hidden window from a slow one: a window the compositor doesn't draw
gets no frame callbacks, and eframe then runs only `logic`, every
250 ms. Writing on a worker keeps the smoke run under the GUI's own
never-block rule. Reopening with the lenses costs one open, where
waiting for the probe before the first open would delay every file's
first frame by the probe.

Tested (kittest on lavapipe, `crates/app/tests`):

- `overlay.rs`: after 2 s of playing, every line has its number
  (decode, upload and render on the CPU and through lavapipe's
  timestamps, UI frames, frames shown, draws, the viewer's size and
  scale, the cache, the slots, RSS and faults), and F3 takes it away.
- `settings.rs`: each setting reaches the player's config at once, past
  the range lands on the range's end, the budget in force is shown,
  Restore defaults keeps the folder; a cache the flag set stays its own,
  greyed out. Unit tests: an old stored copy and a wild one load.
- `raw.rs`: a two-lens Matroska file (`media::encode::mux_video_streams`)
  opens on one stream, then both; each column is pixel for pixel the
  flat still of its frame at `raw_place`'s place, black around them
  (a paint one pixel off fails it, checked by mutation); a drag leaves
  the view; the grid equirect after it is projected again. render's
  `the_flat_pass_matches_the_reference`: 52.76, 50.73 and 52.38 dB
  against floors of 49, 47 and 49, with a control at 10 dB.
- `smoke.rs`: the run plays, measures, shoots and writes, every field
  checked (the screenshot 960 × 600 from a 1600 × 1000 window, no stage
  sample missed, presented 1.0 with no refresh rate); a clip that can't
  open ends the run with `not_found`. The watchdog (slice 9): with no
  pass at all it writes `timed_out` saying the UI thread is stuck, and
  exits 1; with logic alone it says that logic ran; a finished run's
  document is left alone, and only the exit comes after the stall.
  testkit's `the_lock_is_read_from_the_users_graphical_session` checks
  the `loginctl` rule, and xtask's report test the locked summary. `contract.rs`: the hidden flags'
  usage errors, `no_display` before any window, and not in `--help`.

Revisit if: H2's screenshots show the overlay unreadable over bright
footage; a camera writes its lenses in streams of different sizes (the
raw view's reopen then doesn't fire); M3's stitcher replaces the raw
view; or winit stops reporting the refresh rate on a compositor Pat
uses.

*Updated 2026-11-11 by D67 (M3.8):* the raw view's reopen opens
exactly two lenses as a frame-locked pair (`Player::open_locked`), so
its two columns show one clip time. Any other count opens with
`open_streams`, as before. A pair whose tables differ, or a file
without them (Matroska), is refused and plays unlocked as before.

- `raw.rs`'s `the_raw_view_locks_an_mp4_pair` checks it on a two-lens
  64² MP4. Its control is the Matroska file, refused with `"timing"`.
- With two streams or more, the overlay's video line shows `unpaired`
  and `pair_wait`. Its share dropped is of pairs for a locked pair,
  whose drops count once a pair and frames shown once a lens ("shown
  1798 (899 pairs)   dropped 2 pairs (0.22%)"), and it shows the frames
  the presents' cadence skips apart from drops ("skipped").
- The smoke document's frames gain `unpaired`, `pair_resyncs` and
  `skipped`, and its result a `lock` (`status` and a refused lock's
  `field`; `docs/cli-json.md`).
- The Tier 1 smoke run of a camera pair muxes it as MP4, so that it
  locks: locked, 0 unpaired, 0 resyncs and `pair_wait` recorded. Its
  control is the Matroska pair, refused with `"timing"`, with no
  `pair_wait`.
- `gui_smoke` judges a locked pair's drops as a share of pairs, and the
  X5 raw view's run fails when its lenses didn't lock, or any present
  showed them apart or the pair resynced. `the_gates_fail_what_they_say`
  plants a document for each.
- The app passes `LockRefused` and `LensShort` over until M3.10 gives
  them notices.

*Updated 2026-11-11 (review-fix slice):* the smoke run can hold decode
back, so that hw-test sees the UI while decode falls behind, which
gui_smoke never did (its clips decode in time on odin). Three hidden
flags, each only with `--smoke`: `--smoke-decoder DECODER` plays on
the decoder named; `--smoke-decode-floor-ms MS` (1 to 500) makes each
stream hand out at most one frame a floor, held on the decode worker's
thread; and `--smoke-control-ui-waits` makes the UI wait, after each
pass's tick, for the next decoded frame (at most 250 ms a pass). The
document's result says what was asked (`asked`).

`gui_decode_behind` (`crates/cli/tests/tier2_gui.rs`) makes three runs:
run 0, decode held to 20 fps on a 30 fps clip on the default path;
run 1, VA-API with its frames copied (`SPHERECUT_ZERO_COPY=0`) on the
noisy 5.7K 10-bit perf clip, which is behind where VA-API is slow, as
on odin; and run 2, the control, run 0 with the UI waiting. Each run's
precondition is that decode was behind: at most 85 % of the frames
expected shown after the first second, or the run fails (run 1's is
inconclusive instead, since a fast VA-API keeps up). The gates are
gui_smoke's own UI gates: 90 % of the UI frames expected presented, a
p99 of at most 1.5 refresh periods, and no blocking call on the UI
thread. The control must fail them as a slow UI in a window drawn,
and must block; one that passes fails the test (D32). The report has a
section for it ("UI while decode falls behind").

The control breaks D34's rule that the UI thread never waits, on
purpose and only under `--smoke`; each wait is a `may_block`, so it
shows in `blocked_on_ui_thread`. Considered: a cargo feature on the
app, turned on through the cli's dev-dependency, as D30's
`fault-injection` is. It would rest on feature unification in
hw-test's `--all-targets` release build to reach the binary the GUI
tests run, so a build of the binary alone would lack the flags and the
test would fail for that rather than for the UI; a hidden flag in
every build is plainer, and costs nothing unused.

*Noted 2026-11-12 (odin at 0b3ab9b, PR #35):* `gui_decode_behind`'s
run 1 failed its UI gates in all three samples, with decode behind
(19 to 21 % of the frames shown). It presented 74 to 78 % of the UI
frames, at a UI p99 of 92.7 to 122.3 ms, while the UI's own work was
1.4 to 2.1 ms at p95 (`hw-reports/odin-0b3ab9b4d0.md:1753` and
`:1770`, `hw-reports/odin-0b3ab9b-behind-2.md:233` and `:250`,
`hw-reports/odin-0b3ab9b-125.md:233` and `:250`). Run 0 passed, and the
control failed as it must. A short slice traces the stall on odin and
fixes it before huginn's run, beside M3.5. That is the working default
until Pat answers the card of 2026-11-12 (PROGRESS's Known issues).

*Noted 2026-11-13 (the VA-API stall slice, D79):* with the drain,
`gui_decode_behind`'s run 1 passes. On odin at 6675318 the official
test failed run 1 with the drain off (0.75 presented, UI p99 110.3 ms)
and passed it with `download` (0.995, 18.4 ms;
`hw-reports/stall-followup-2026-11-12/report.md`). With
`SPHERECUT_VAAPI_DRAIN=download` it then passed 3 of 3, run 1
presenting 0.994 to 0.995 at a UI p99 of 18.1 to 18.5 ms with 0.17 to
0.18 of the frames expected shown, so still behind, and run 2's control
failed as it must (`hw-reports/stall-tier2-2026-11-12/report.md`,
section 2). The smoke document now has `vaapi_drain`, `stages.drain`,
a `drain` block and, with `SPHERECUT_GATE_PROBE`, a `probe` block;
hw-test's GUI report prints them. The card of 2026-11-12 was withdrawn;
the card of 2026-11-13 asks Pat whether to accept the drain's cost in
frames shown (D79), and `download` is the working default until Pat
answers.

*Updated 2026-11-29 by D70 (M3.10):* a camera's pair reaches the raw
view now only through View ▸ Raw lenses or when it can't be stitched:
a lock refused, no calibration a stitch reads, a camera the table
doesn't stitch, a source `validate` refuses, a rig the builder or the
packer refuses, or a project that treats the file as one picture or
whose source is a camera's EAC pair, each with a notice that says why
(D70); lenses open in another order than the source names them are never
stitched (D70's R2). While
the lock is still pending nothing of the pair is drawn (the viewer says
"Decoding…" until a first picture) and no notice is raised (M3 plan
section 9; the order, the pending lock and the EAC pair are D70's fix
round's, 2026-11-30, R2, R6 and R26). A locked pair with a
calibration, a rig and Raw lenses off is stitched and is no raw view
(`AppState::raw_view` is false when `AppState::stitched` holds). Under
Raw lenses each lens has its 90° and θ_max circles drawn over it. A
non-equirect source of one stream and three or more lenses are shown
flat as before.

- The smoke run gains two hidden flags, each only with `--smoke`:
  `--smoke-raw-lenses` (View ▸ Raw lenses from the first pass) and
  `--smoke-yaw DEG` (the first view key turned DEG in yaw from where it
  looks, one "Turn the view" step, the run starting once that view is
  painted; a run that can't turn it plays unturned with a warning). A
  camera's file now waits, within the first frame's 60 s, until its
  open has ended: the pair stitched, or its lenses with Raw lenses
  asked or a notice that says why.
- The document's result gains `stitched` (every pass from the one the
  run began to play in to its last showed the pair stitched) and, for
  each stream, `decode_ms` (its own decode times: `recorded`, `p50`,
  `p95`, `p99`, `max`), and `asked` gains `raw_lenses` and `yaw`;
  `pair_resyncs` is the cache's own count since the run began, where
  the perf counter, copied from the cache every 250 ms, could miss a
  resync of the last quarter second. The schema stays
  `spherecut.smoke/1` (`docs/cli-json.md`).
- `gui_smoke` plays the X5 raw view's run with `--smoke-raw-lenses`, and
  clip 8 stitched with `--smoke-yaw 90` under the pair's gates and its
  own (`stitched`, 99 % presented and each pass's own work at a p99
  under one refresh period, D53's reading of "UI p99 within refresh",
  D70). hw-test's GUI report counts a locked pair's frames shown
  in pairs, saying so in the cell, and says of each run whether it was
  stitched, with each lens's decode p50 beside `render_gpu`'s.

*Updated 2026-12-04 by D71 (M3.14):* the settings gain
`Settings.proxies`, `Off` or `WhenPresent`, the viewer's and never the
project's, a stored copy without it loading as `WhenPresent`
(`the_proxies_setting_is_stored_and_old_copies_load`). View ▸ "Proxies
(LRV)" sits beside Raw lenses and the Settings window has "Play the LRV
when present"; either reopens the player at the same time with nothing
in Edit's history (`the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing`),
and Restore defaults, turning proxies on from `Off`, asks for the
lookup and says what it found as they do
(`restore_defaults_says_what_the_lookup_found`, the fix round's L15).
The overlay's first line says "proxy" while the LRV plays
(`the_overlay_says_proxy`), and the smoke runs keep proxies `Off`
(`run.rs`'s smoke settings), so a smoke run measures the master.

## D41. The submit gate

*2026-10-30, M1 slice 9, from odin's GUI runs with zero copy the
default for Vulkan Video (D25). Updates D25 and D36.*

What:

- **Why the window still missed refreshes.** At 36041f7 `gui_smoke` on
  odin (RX 7600, RADV on Mesa 26.2.5, GNOME's mutter on Wayland)
  presented 95 % and 94 % of the refreshes on the noisy 5.7K 8- and
  10-bit clips, with 39 and 44 late UI passes after the first second,
  while the UI's own work stayed under 1.5 ms and acquiring the surface
  under 0.2 ms. Every late gap came after a pass had presented: the
  compositor showed the frame late. The cause is in RADV and the amdgpu
  kernel driver. From acquire to present RADV adds the swapchain image
  the app holds to its device's global buffer list
  (`radv_wsi_set_memory_ownership`), so every submission on that
  VkDevice meanwhile, from any thread, lists it; amdgpu's CS ioctl
  makes each submission a writer of every buffer in its list
  (`amdgpu_cs.c`); and the compositor waits for the image's writers
  before it shows it. So it waited for whatever else was submitted in
  that window: FFmpeg's Vulkan Video decode on the shared device (about
  40 ms for a 5.7K I-frame), the copier's copy, an upload with its
  mips. In the diagnostic runs (branch `diag/late-ui`) 20 of 27, 32 of
  37, 25 of 28, 53 of 54 and 5 of 5 late passes had such a submission
  in the window, and the rest an I-frame decode still running. Only the
  UI's own VkDevice counts: VA-API, and FFmpeg's Vulkan on a device of
  its own (the copy path), don't.
- **The gate** (`core::gate::SubmitGate`, one a device:
  `Gpu::submit_gate`, and for the shared device also in its
  `VkDeviceHandles`). The viewer's `prepare`, which egui-wgpu runs
  before it acquires the surface, closes it; its `paint`, which runs
  after, opens it 2 ms on (`HOLD`), which covers egui's submit and the
  present. The next pass's logic, which follows the present, opens it
  at once, and one closed and not opened opens by itself after 20 ms
  (`CLOSED_AT_MOST`). Every other submitter waits at it right before it
  submits: FFmpeg in the device context's `lock_queue`, which is ours
  (one thread a queue, as FFmpeg's own, then the gate; FFmpeg 6.1 to
  9.0 call it around every submission, and 8.1 and 9.0 mark it
  deprecated, to go at libavutil 62), the copier before its
  `vkQueueSubmit2`, and the uploader before each `queue.submit`. The
  UI thread never waits: a wait on it passes at once.
- **Measured** on odin with the diagnostic build, whose gate was this
  one with the hold as a switch: late passes 27 → 1 and 37 → 2 on the
  5.7K 8-bit clip, 54 → 2 on the 10-bit one and 5 → 3 on the X5 pair;
  presented 95.8 % → 99.9 % and 91.7 % → 99.8 %, the UI's p99 49.9 →
  17.05 ms, nothing dropped. The longest wait was 2.1 ms. A hold of
  5 ms did no better. The 1 to 3 left are 26 to 33 ms with nothing
  submitted in the window: the compositor's own. Built as here
  (0a72983), `gui_smoke` on odin passed all five runs: 99.8 % to
  99.9 % presented, the UI's p99 17.0 to 17.1 ms, nothing dropped, one
  late pass a run (28 to 30 ms, nothing slow in its gap); 14 to 1023
  submissions waited a run, the longest 2.3 ms.
- **What it costs**: a submission waits at most egui's pass after the
  acquire plus the hold, about 2 ms a refresh, and FFmpeg's other
  threads find that queue held meanwhile. The runs with the gate
  dropped no frame; the Tier 2 playback benches have no window, so
  nothing closes the gate there. The `decode` and `upload_cpu` stages
  count the waits: in the window on odin their p50 went from about 0.7
  to 2.8 ms and from 1.2 to 3.1 ms at 5.7K.
- **Tests**: core's unit tests (a submission waits from the close to
  the hold after the acquire; a close with no acquire, or one opened,
  lets it through; the UI thread never waits). render's
  `shared_vulkan` on lavapipe: FFmpeg's upload, the copier and the
  uploader each wait at a closed gate (FFmpeg's part fails with the
  queue locks unset, checked). app's
  `the_viewer_closes_the_submit_gate_around_each_paint`. The smoke
  document's `submit_gate` (`waits`, `longest_ms`), in hw-test's GUI
  report.

Tried in the diagnostic runs, and worse: mailbox presentation (23 late
passes against 30 to 35), a frame latency of 3 (25), skipping the copy
(38) or the copy and its GPU work (46), since the decode alone does it,
and uploads without mips (5 and 16 in two runs). A device of the UI's
own would avoid it, since RADV's list is per device, but path B shares
the device by design (D25). Waiting for the decoder's fence instead
doesn't help: the fence is added when the decode is submitted.

Revisit if: RADV stops listing the held image in every submission, or
amdgpu stops marking each submission a writer of its whole list; a
compositor shows frames without waiting for their writers; FFmpeg
stops calling `lock_queue` (libavutil 62), which would take FFmpeg's
decodes out of the gate; or a benchmark with a window shows the hold
costing decode time.

*Noted 2026-11-13 (the VA-API stall slice, D79):* there is a second
route to the compositor's wait, which no submit gate covers: the VM's
page-table gate. When the process frees a mapped buffer without
`AMDGPU_VM_DELAY_UPDATE`, the kernel's clearing job waits for every
fence the VM owns, VCN's queued decodes among them, and every later
submission in the VM waits for that job (read, Linux 7.2.9
`amdgpu_gem.c` 779-787, `amdgpu_vm.c` 1550-1597, `amdgpu_cs.c:1195`).
RADV and radeonsi share the VM through one drm file (read, Mesa 26.2.5
`amdgpu_winsys.c` 476-482), so a VA-API decoder's download, which frees
a staging buffer of the whole frame, held the window's next frame for
the VCN work queued then. The gate can't help: it holds submissions on
the UI's VkDevice for a few milliseconds around the present, while the
decodes the clearing job waits for came through radeonsi, outside it,
and were queued before. So "VA-API ... don't" above holds for the held
image's route only. D79 drains VCN before each download instead. Whether
FFmpeg's Vulkan Video on a device of its own (the copy path) gates the
same way, through frees in the same VM, is inferred, not measured.

## D42. The real-time gate plays as the app does

*2026-10-30, M1 slice 9, from odin's H3. Updates D34 and D37.*

What:

- **The gated run is the app's default path.** The gated runs of
  `bench_playback_realtime_5k7_8bit` and `_10bit`, and of
  `bench_playback_stitched_samples` within the criterion, play `Auto`'s
  pick as the app plays it by default (D25): where `Auto` picks Vulkan
  Video and the rendering GPU's device can be shared, on that GPU
  opened again with its device shared, the frames decoded there and
  copied out on the GPU (path B), under `ZeroCopy`'s default. Their rows
  are named `<clip>, Vulkan (Auto, zero copy)`. Where `Auto` picks
  VA-API, whose frames the app copies unless `SPHERECUT_ZERO_COPY=1`,
  or the device can't be shared, the gated run copies as before, and a
  note says why. A gated zero-copy run also fails if the GPU refused a
  frame or took none. `Auto`'s copy path is then recorded, 20 s, as
  `<clip>, Vulkan (Auto)`, beside the other kind and software.
- **Why.** H3 at 0d491ae (PR #12) failed both 5.7K gates on Vulkan
  Video's copy path, which the app on odin no longer takes. The 10-bit
  clip dropped 69 frames between seconds 5 and 9 and its unthrottled
  seconds fell to 11 to 15 fps; the 8-bit clip's fell to 27. A rerun
  of the 10-bit clip passed; one of the 8-bit clip fell further, to 21.
  The copy path downloads every frame into the frame cache, and
  Vulkan Video's download buffers are mappings advised
  `MADV_HUGEPAGE` (D30, m1-plan amendment 18). With odin's THP defrag
  at `madvise`, a fault in one compacts memory directly when free
  memory is fragmented; odin then had about 46 GB of page cache and
  4.5 GB free, and over the failing run `compact_stall` rose by about
  15 000 and `thp_fault_fallback` by 12 500, while the cache filled
  with 160 to 200 new frames of 25 or 50 MB. With 15.7 GB free the
  10-bit rerun passed. Path B downloads nothing, so this can't slow it.
- **Measured** at 8d5c943 on odin, twice, with about 15.5 GB free:
  both gates passed on path B, unthrottled at 128 to 131 fps on either
  clip, nothing dropped, decode-dropped or late after the first second,
  2385 to 2388 frames taken on the GPU a run and none refused. `Auto`'s
  copy path, recorded, ran at 108 to 129 fps (8-bit) and 63 to 109
  (10-bit), nothing dropped; with memory to spare, no compaction.
- **What stays recorded, not gated:** the copy path's slump where
  memory is fragmented. It touches Vulkan Video's copy path only
  (VA-API's buffers come from `av_buffer_alloc`, amendment 18): the
  app takes it where the device can't be shared or with
  `SPHERECUT_ZERO_COPY=0`. PROGRESS lists it as a known issue.

Rejected: gating both paths, which would fail odin on a path its app
doesn't play; and dropping the huge-page advice, which brought back
H1's 4 KiB faults (a new 5.7K P010 frame took about 12 000, and the
cache filled in 7 s instead of 2.5).

Revisit if: the app's default path changes (D25); a machine whose
device can't be shared runs the gate on the copy path and slumps; or
the copy path's buffers are allocated ahead of the decode, off its
thread.

## D43. A1's MCP layer, schemas and roots

*2026-10-30, at A1's start, with a prototype of each of D23's three
open choices. Updates D23.*

What:

- **Our own MCP layer**, synchronous, on `serde_json` and std threads,
  in a new crate, `spherecut-agent`. It serves 2025-06-18 and
  2025-11-25 through `initialize`. A request that carries 2026-07-28's
  `_meta` gets -32022 with those two listed, which is how a client that
  asks for 2026-07-28 first learns to fall back. 2026-07-28 itself
  (`server/discover`, stateless requests) waits until a client needs
  it, as PLAN says for our own layer.
- **Schemas written by hand**, as JSON in `docs/agents/schemas/`,
  compiled in with `include_str!`, so what the docs show is what the
  server sends. Tests hold each to its Rust request type: every
  property in the schema deserializes, nothing else does, and the
  required ones are required.
- **rustix** (`=1.1.5`, now `=1.1.6` (D22), the version the lock
  already has through tempfile and Wayland; features `std`, `fs` and
  `stdio`) for `openat2`, for reading a directory through its
  descriptor, and for the stdout guard; its `net` feature gives
  `SO_PEERCRED` in A3. The agent crate has no `unsafe`.

Why, from the prototypes (scratch crates in the cloud workspace,
kernel 6.18, 2026-10-30):

- **rmcp 3.8.0** (2026-10-26; 3.7.0 was D23's), `default-features =
  false, features = ["server"]` on tokio's stdin and stdout, did
  everything asked of it: `initialize` at 2025-06-18 and 2025-11-25
  (an unknown revision got 2025-11-25), `ping`, `tools/list`,
  `tools/call`, cancellation (the call's token fired at once and no
  response followed), `server/discover` and a modern `tools/list`, and
  -32022 for an unknown modern revision. It is 51 crates: tokio becomes
  a normal dependency, and 12 are new to `Cargo.lock` (chrono,
  dyn-clone, pastey, ref-cast and its derive, rmcp, schemars and its
  derive, serde_derive_internals, tokio-macros, tokio-util). The
  stripped server was 2.5 MB, against 0.7 MB for ours. Two things went
  against what PLAN asks. Every tool here is blocking work (FFmpeg, the
  GPU), so each runs in `spawn_blocking`, and when stdin closed with a
  call in flight the server waited for the call to finish (1.4 s of a
  1.5 s call; `look` may run 50 s, and PLAN says the server exits within
  2 s). And a malformed line got no answer, where JSON-RPC answers
  -32700 with a null id. Both could be fixed with our own reader in
  front of rmcp, which is a good part of our own layer anyway.
- **Our own layer's prototype**, 132 lines, answered the same session
  in about 1 ms a request, answered the malformed line with -32700 and
  then the next request, stopped a cancelled call (no response for it),
  stopped the call in flight and exited 5 ms after stdin closed, and
  answered modern requests with -32022. The real layer adds framing
  limits, progress, a limit on calls at once and a guarded stdout; D23's
  estimate was 800 to 1,500 lines. PLAN's tests need our own Rust client
  that speaks the protocol in either case.
- **The cost** is that we track MCP's revisions ourselves. Every client
  D23 checked can use the handshake; Claude Code asks for 2026-07-28
  first and falls back.
- **schemars 1.2.3** on `look`'s request type gave draft 2020-12, but
  with `$defs` and a `$ref` for every nested type, `anyOf` with `null`
  for every `Option`, `oneOf` of constants for each enum, formats JSON
  Schema doesn't define (`uint32`, `double`) and the properties in
  alphabetical order. Each needs a setting or a rewrite to give the flat
  schema clients handle best (Claude Code leaves out tools whose schemas
  it can't read; D23's research). By hand, the schema is exactly what
  clients get, and its descriptions are the documentation.
- **openat2** through rustix and through a `libc` syscall behaved alike
  on all eleven cases: a file in the root, one in a subfolder and a link
  inside opened; `..`, `sub/../..`, an absolute path outside, a link out
  of the root, `/proc/self/fd/N` and a link to it failed with `EXDEV`;
  a dangling link with `ENOENT`. `libc` needs `unsafe` for the syscall
  and for `open_how`, which is `non_exhaustive` there and so has to be
  zeroed, and more for reading a directory from a descriptor
  (`fdopendir`). rustix wraps all three safely and is in the tree
  already (1.1.5 through tempfile, and the Wayland crates), with
  bitflags and linux-raw-sys.

Rejected: rmcp, for the runtime it brings to blocking work, its
handling of stdin closing and of malformed lines, and its pace (16
releases since 2026-07-28); schemars, for the rewriting its output needs;
`libc` calls, for the `unsafe` they add to a crate that needs none.

Revisit if: a client Pat uses needs 2026-07-28 (then `server/discover`
and requests with `_meta`, from D23's research), or the schemas outgrow
what is easy to keep by hand (M9's tool count is still 12).

*Updated 2026-10-31*, after A1's local-model runs
(`docs/research/a1/local-models-2026-10-31.md`): a property of two
types (every time: a string or a `[num, den]` pair) is an `anyOf` of
plain types, `{"type": "string"}` and `{"type": "array"}`, with the
array's `items`, `minItems` and `maxItems` beside it, rather than
`"type": ["string", "array"]`. Both are valid JSON Schema, but
llama.cpp's template engine fails gemma-4's chat template on a list of
types under `items` (HTTP 500, "filter-mapping not implemented", on the
first request), and renders the `anyOf`. `schema::validate` takes the
`anyOf`'s types as the value's choices, so its errors are unchanged
(the bare-number hint included); the lint refuses a list-valued `type`
and any `anyOf` but two or more distinct plain types with no `type`
beside them, and still any combinator at the root (PLAN A1). tools/list
grew from 6,976 to 7,033 bytes of A1's 7,168.

## D44. A1's MCP server: the protocol and its conventions

*2026-10-30, A1.1. The protocol half; A1.3 adds results that end
early and `spherecut call`, A1.4 images. From `docs/design/a1-plan.md`
sections 3 and 4 and its amendments.*

What, as `crates/agent/src/rpc.rs` serves it:

- **Revisions.** `initialize` serves 2025-11-25, 2025-06-18, 2025-03-26
  and 2024-11-05, answering with the client's when it is one of them and
  2025-11-25 otherwise. A request in 2026-07-28's form (its revision in
  `_meta`, or `server/discover`) gets -32022 with `data: {supported,
  requested}`, as 2026-07-28's `schema.ts` has it, which is the signal
  for a client to fall back to `initialize` (D43). The two oldest
  revisions allowed JSON-RPC batches; a batch gets -32600 here, since
  no client is known to send one.
- **Lifecycle and errors.** Before `initialize`, everything but `ping`
  gets -32600; so does a second `initialize`. Malformed JSON gets -32700
  with a null id; a batch, a bad id or a line over 1 MiB gets -32600; an
  unknown method -32601; `tools/call` naming no tool or an unknown one,
  or with arguments that aren't an object, -32602. Everything else that
  fails is a tool's error: an `isError` result whose text is
  `{"error": {code, argument, message, valid, next}}`, under 500
  characters, with no text from a media file in it. The codes are in
  `error::codes` and `docs/agents.md`.
- **Results.** `content[0]` is the response as JSON text;
  `structuredContent` repeats it unless the result has an image (Claude
  Code's issue 54737). Every response has `warnings`.
- **Images (A1.4).** look's image follows its text as `{"type":
  "image", "data": <base64>, "mimeType": "image/jpeg" | "image/png"}`,
  and the result then has no `structuredContent`. Its base64 stays
  within the image budget, 60 KB unless `--image-budget-kb` says (1 to
  5,000; amendment 19): a JPEG's quantizer steps up from 3 to 12 until
  it fits, and a PNG past it is `image_too_large` at `format`. JPEG is
  FFmpeg's mjpeg encoder (`media::encode_jpeg`), PNG the render crate's
  (amendment 9), so no image crate is added. The text says what each
  tile holds, where it is (`rect`), and how its frame was decoded.
  With `output`, the image is written under the write root instead (up
  to 4096 px) and only its path is returned.
- **Threads and time.** A reader answers `initialize`, `ping`,
  `tools/list` and notifications at once; calls wait in a FIFO (at most
  8, then `busy`) for one of 2 workers. A call has 50 s from its
  request's arrival. At its deadline its stop token fires, which
  FFmpeg's interrupt callback sees; 2 s later, a call still running is
  answered `timed_out` by the reaper, its worker is retired and
  replaced, and its late result is dropped. After 4 such workers the
  server exits 1 so that the client starts a fresh one. A cancelled
  call gets no response. Progress goes out only for a request with a
  `progressToken`, at most every 250 ms, always increasing.
- **Ending.** When stdin closes, every call is stopped, and the server
  waits up to 1.5 s for them. If one is still inside a call, the CLI
  leaves through `_exit` (D28), so that no exit handler of Mesa or libva
  runs under it.
- **stdout is the protocol's alone.** Before anything else, `spherecut
  mcp` takes a close-on-exec copy of fd 1 for the protocol and points fd
  1 at stderr, where tracing's logs go too. A stray print from FFmpeg, a
  driver or a dependency can't corrupt a message.
- **Lazy setup.** `initialize` is answered before FFmpeg or a GPU is
  touched (well under PLAN's 1 s); the first call that needs them sets
  them up.
- **Untrusted text, two levels.** Fields typed as media text (tags and
  their keys, vendor strings, names from a folder, FFmpeg's log lines)
  go through `text::field`: Cc, Cf (bidi controls, zero-width
  characters, the BOM, the tag characters), Zl, Zp and the variation
  selectors become U+FFFD, and the string is cut at 1 KiB. The whole
  response then goes through `text::sanitize`, the same replacements
  but newlines and no cut, as a backstop for a field an op forgot.
- **No tool starts a process.** The doctor tool runs media's doctor
  without its `rpm -q` package query, so its Fedora fixes say "install"
  where `spherecut doctor` in a terminal would say "swap", and its
  description says so. Its `render_node` must be `/dev/dri/renderD`
  and digits, and a character device.
- **Tools.** Each is a hand-written schema in `docs/agents/schemas/`
  (D43); its root description is the tool's description. Annotations:
  `readOnlyHint` true, `idempotentHint` true, `openWorldHint` false.
  Tests hold every schema to the lint (draft 2020-12, an object root,
  `additionalProperties: false`, known keywords only, a description on
  every node, snake_case names) and to its request type, A1's list to
  6 KiB of the 12 KiB PLAN allows through M9 (5 KiB until look's schema
  alone took 2.4 KB, amendment 32), and the instructions to 1,500
  characters. `tools/list` leaves each schema's `$schema` out: 2020-12
  is the dialect both revisions assume. With `--allow-write`, look's
  annotations say it writes (`readOnlyHint` false) but never destroys
  (`destructiveHint` false), since it only creates new files.
- **Results that end early (A1.3).** A result's text stays under 40,000
  characters (`limits::RESULT_CHARS`), below the 50,000 past which
  Claude Code saves a result to a file instead of showing it. An op
  keeps under it, and under its deadline, by returning what it has
  finished: probe's list of files says `complete: false` and names the
  rest in `not_done`, by index, and a folder's page ends early with a
  `next_cursor` from there, each with a warning that says which limit
  it was. A file that fails is an entry with `ok: false` and its error,
  which names the argument, not the call's error, so one bad path among
  64 costs no retry. `tools.rs` refuses a result past the limit with
  `out_of_range` as the backstop. A cancelled call is never a partial
  result.
- **`spherecut call` (A1.3).** One tool run from the command line
  through the same schema, op, roots and limits, printed as D27's
  envelope `spherecut.call/1`: `result` is exactly what MCP's
  `structuredContent` would be (a test runs each tool both ways), and an
  error is the object MCP's text holds under `error`. Exits are D27's:
  1 for a tool's error, 2 for usage (JSON that doesn't parse, an unknown
  tool, `bad_argument`, a bad root), 3 for `no_gpu`, 4 for SIGINT. A
  tool's image (A1.4) is written to a new file in `--image-dir` (the
  temporary folder by default), `spherecut-<tool>-<ms>-<n>.jpg`, never
  over another, and the envelope's `images` lists the paths; the test
  checks the file's bytes against MCP's base64.

Why: each rule is one a client or the spec forces, or one the review of
the A1 plan found missing (its amendments 4, 6, 20, 21 and 26). The
reaper answers for a stuck call because a deadline that only works when
the work cooperates fails exactly when a driver or a network mount
hangs, and two such calls would stall every tool for good. The older
revisions cost one line each, and some clients (Zed, goose, opencode)
are not yet known to be on 2025-06-18.

Tests: `crates/agent/tests/protocol.rs` (in process, with fake tools
that are slow, stuck, panicking or busy), `crates/agent/tests/fuzz.rs`
(the reader under arbitrary bytes and JSON: no panic, at most one
response a line, every request's id back once and of the same type),
and `crates/cli/tests/mcp.rs` (the real `spherecut mcp`: both current
revisions, the stdout guard, Codex's ten variables, `initialize` before
FFmpeg, the exit when stdin closes; and `call` against `tools/call`, its
exits and its SIGINT). probe's partial results are tested in
`ops/probe.rs` with a call made to expire between two files, and the
largest results in `crates/agent/tests/probe.rs`. look's images, modes,
labels and limits are tested in `crates/agent/tests/look.rs` on lavapipe,
and doctor's file and speed in `crates/agent/tests/doctor.rs`.

Revisit if: a client sends batches (then serve them for the revisions
that had them), a client needs 2026-07-28 (D43), or the 2 s grace proves
too short for a call that does stop.

## D45. A1's roots: how an agent's paths are opened

*2026-10-30, A1.2. From `docs/design/a1-plan.md` section 5 and its
amendments 4, 10, 17, 22, 23 and 24.*

What, as `crates/agent/src/roots.rs` does it:

- **The roots.** `spherecut mcp --read-root DIR` (repeatable; the
  working directory when none is given) and `--allow-write --write-root
  DIR` (both or neither; the write root is read from too). Each is
  opened at start as an `O_PATH | O_DIRECTORY` descriptor, and its
  canonical path read back from `/proc/self/fd`. A root that doesn't
  exist or isn't a folder, a kernel without `openat2` (before Linux
  5.6), or no `/proc` stops the server with exit 2 and a line on
  stderr: the roots are the user's configuration, and couldn't be
  enforced.
- **Which root.** A relative path is under the first read root (the
  write root, for an output). An absolute one is under the root whose
  given or canonical form is its longest prefix, by component, so a
  root given through a symlink matches both ways. The match is lexical;
  the kernel resolves the rest.
- **Opening.** Every open is `openat2(root, rest, flags | O_CLOEXEC,
  RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS)`, `EAGAIN` tried three times.
  A file is opened `O_RDONLY | O_NOCTTY | O_NONBLOCK`, must be a regular
  file by `fstat` (so a FIFO or a device is refused without blocking),
  and is then made blocking. A folder is opened `O_DIRECTORY` and read
  with rustix's `Dir`, sorted by name, at most 10,000 entries, symlinks
  listed as links rather than followed.
- **The kernel's answers as codes.** `EXDEV` (`..` out, an absolute
  symlink, a link out) and `EAGAIN` after the retries are
  `outside_roots`, whose `valid` lists the roots to 250 characters;
  `ENOENT` (a dangling link included) and `ELOOP` are `not_found`;
  `ENOTDIR` is `not_a_folder`; `EACCES` is `not_found`, "can't be read".
  No error carries a name from the file system, only the argument's.
- **Media reads what was opened.** An `Opened` holds the descriptor and
  lends media a `Source { open: /proc/self/fd/N, name }` for as long as
  it is borrowed, so the number can't come to name another call's file.
  Opening that path reopens the file itself, not a name in the folder:
  a file renamed, replaced or swapped for a symlink after the check is
  not what is read. probe and detection read `open`, and report and
  match extensions on `name`, the agent's path (A1.4 brings the video
  opener). FFmpeg's confinement (D24) applies unchanged on top.
- **Outputs.** Only with `--allow-write`, else `write_refused`. The
  output's folder is opened beneath the write root (`O_PATH`), and the
  file created in it `O_WRONLY | O_CREAT | O_EXCL`, mode 0644: anything
  at the name, a symlink or a dangling one included, is
  `output_exists`, and nothing is followed or replaced. A path outside
  the write root is `outside_roots`. The file is unlinked through its
  folder's descriptor unless the op keeps it, so a failed or cancelled
  call leaves nothing for a retry to trip on.

Why: a string check on paths fails to `..` races, symlinks and
`/proc/self/fd`, and FFmpeg, probe's box reader and detection all open
by path. `openat2` makes the kernel enforce the root on every open, and
the `/proc` path makes every later open of the same call read the same
file without changing a `MediaBackend` signature.

What the roots don't do: they limit what Spherecut opens for an agent,
not what the agent can do. An agent that runs commands can read the
user's files without Spherecut; the roots keep Spherecut from being a
way around the agent's own sandbox (`docs/agents.md`, A1.7).

Tests: `crates/agent/tests/roots.rs` (`..`, absolute paths out, symlinks
out and in, dangling and looping links, `/proc/self/fd/N`, a FIFO
without blocking, a folder as a file, a file swapped after the open and
one swapped for a symlink between calls, a symlinked root, two roots,
bad roots, the error's size with forty roots, listings, and every
output case), and `crates/media/tests/source.rs` (probe reads `open`
and names `name`, in its report and its errors).

Rejected: a custom `AVIOContext` over the descriptor for FFmpeg and
positional reads for the box reader, which would be cleaner but change
every `MediaBackend` signature, the fakes and the GUI for the same
guarantee.

Revisit if: `/proc` can't be relied on (a sandbox without it), or M2's
projects open media through the same path.

*Updated 2026-12-02 by D73 (M3.16):* `edit`'s `apply_profile` opens a
stitch profile by its path as every file is opened, through
`Roots::open_file`, beneath a read root or the write root, which is
read from too, and reads it through the descriptor the roots opened,
never by its path again; a path outside them is `outside_roots` at
`edits[i].path`. The window's stitch folder,
`$XDG_CONFIG_HOME/spherecut/stitch` or `~/.config/spherecut/stitch`,
is reached only when a root holds it: a `--read-root` or
`--write-root` at it or above it, or, with no `--read-root`, the
working directory (the default read root) when the server starts in it
or above it, as one started in the home folder does. To keep it out of
reach, the server starts in a project's folder neither in the config
folder nor above it, with a write root that doesn't hold it either, or
is given roots that don't hold it (docs/agents.md). `project create`
reads no stitch profile: a default would mean opening the store
whether or not a root holds it, and the summary never gives the serial
its folder is keyed by. Whether the roots should refuse the config
folder even beneath a root is left open (M3.16's slice note).

## D46. A1's analyze and check: what each measures

*2026-10-30, A1.5 (analyze) and A1.6 (check). From
`docs/design/a1-plan.md` sections 6.3 and 6.4 and their amendments 33
and 34.*

What `analyze` does, as `crates/agent/src/ops/analyze/` has it. A call
names a `file`, a `kind`, optionally `from` and `to` (look's times: the
whole clip by default, `to` past the end clamped to it) and `buckets`
(1 to 200, 50 by default), and gets that many buckets of equal length,
each with its `from` and its measures, a `summary` over them, and
`complete`.

- **The stream.** `stream` is an index in probe's full report: a video
  stream for timing and motion, an audio one for audio; by default the
  first video stream (not an attached picture), or the first audio.
  Anything else is `bad_argument` at `stream`, whose `valid` lists the
  right kind's indices. A frame number in `from` or `to` needs a
  constant rate (the stream's average rate equal to its base rate), as
  look's times do.
- **Clip time** is D29's: 0 at the first frame shown. Timing takes it
  as the least pts of the stream's packets up to its second keyframe
  (at most 300), which is where media's decoders put it; audio is
  placed on the first video stream's clip time, so that levels and
  frames line up as look and timing give them.
- **Buckets** are exact: bucket i of n starts at from + i/n of the
  stretch as a fraction, and a frame's time is compared as a fraction,
  so a frame on a boundary starts the bucket a call from that boundary
  finds it in. (In floats, 1.2 / 0.4 is 2.9999999999999996, and frame 36
  at 30 fps was counted by two calls.)
- **timing** reads packets only (`media::packets`). Each frame lasts to
  the next pts in presentation order; the last to the first packet past
  `to`, or its own duration at the end. A duration of a tick or less is
  a duplicate timestamp. The nominal duration is the mean of the others
  within 1.5× their median, snapped to a standard rate or the declared
  one when within 0.2 % (or a tick); a duration over 1.5× nominal is a
  gap of round(d / nominal) − 1 frames missing. `vfr` is a spread of
  those regular durations over 1 % of nominal plus a tick. A non-key
  packet under 5 % of the median non-key size is a repeated picture.
  Per bucket: frames, min/mean/max ms, dups, missing, keys, repeats,
  Mb/s; the summary adds the nominal, declared and measured rates, the
  keyframe interval and where each event is (the first 20 times).
- **motion** decodes as look does (D39's choice, the GPU look renders
  on, a download for a frame still on it) from an exact seek to `from`,
  area-averages plane 0 to 64×32 at 0 to 255, and takes the mean
  absolute difference from the frame before. A cut is a difference over
  6× the median of the 15 around it and over 12. The summary says how
  it decoded (`decode`, look's).
- **audio** decodes the stream raw (every channel at its own rate,
  `FfmpegAudio::open_raw`): per bucket the peak and RMS of the loudest
  channel in dBFS (floored at −120), and `clipped`, samples at ±0.999 or
  past in runs of 3 or more on a channel; overall the silences, runs of
  10 ms windows at or below −60 dBFS RMS lasting 0.5 s or more.
- **The deadline.** Every kind measures in order and, once the time
  left is under 1.5 s plus twice its longest step, stops: the result
  holds the buckets finished, `complete: false`, and `next_from`, the
  exact time the next bucket starts, from which a call measures the
  rest. None finished is `timed_out`, whose `next` asks for a shorter
  stretch.
- **Errors** are the agent's (D44): a file that won't open or decode in
  probe's and look's words, `no_audio` at `file`, `out_of_range` at
  `from` past the end, `bad_argument` at `to` not after `from`.

Why: an agent explaining stutter or a bad cut needs numbers over time
that cost a few kilobytes, not frames. Timing without a decode reads an
hour of camera footage in seconds. Buckets keep the answer's size fixed
(200 of them stay under 25,000 characters) whatever the stretch, and
stopping at a bucket's end makes a partial answer one the next call
continues without overlap.

Thresholds, measured on synthetic clips: x264 codes a repeated picture
in 12 bytes once the frame before has been refined, but the first of a
run, after a lossy frame, carries refinement bits: 3.8 % of a P-frame
at CRF 24 with heavy noise, and 10 to 22 % at CRF 16. So 5 %, not the
plan's 2 %, and a repeat after a fine frame can go unseen. AAC lifts a
tone's peaks by up to a dB (FFmpeg's `astats` reads the same) and
ripples a clipped stretch's flat tops below and past full scale: of a
tone clipped twice over, 134 samples count as clipped in its first
quarter second and none in its second, whose peak is −0.34 dBFS. A peak
at or near 0 dBFS is the surer sign in lossy audio; `clipped` is exact
on PCM.

Tests: `crates/agent/tests/analyze.rs` (`jitter-dups`' jitter, gaps,
duplicates and repeats in MP4 and in a Matroska remux; a constant 29.97
in both; `from`, `to` and frame numbers; the largest result's size; a
planted cut; `levels`' sections; a call short of time continued from
`next_from` with every frame counted once; errors), unit tests in each
module, and `synth/tests/packets.rs` (the clip holds what it plants).

Rejected: decoding for timing (a decode can't see a duplicate timestamp
it drops, and costs a hundred times more); per-frame output (an hour at
30 fps is 108,000 rows); a fixed bucket length (an agent asks about a
stretch, and the count fixes the size).

Revisit if: real footage shows repeats over 5 % (a camera's encoder
refining more), or agents ask for more than 200 buckets.

### check

What `check` does, as `crates/agent/src/ops/check.rs` has it. A call
names a `file` and optionally a `target`, and gets `rules`, each `{id,
ok, message, fix}` with `fix` only when it failed, `pass` (every rule
ok), `advice` (what the target recommends and the file doesn't do,
which never fails it) and `warnings`. It reads probe's report and
decodes nothing, so it takes as long as probe. A file FFmpeg can't open
for its damage gets one failed `readable` rule rather than an error, so
that `check archive` on a cut copy answers; a missing file or one that
isn't media is the call's error, as in the other tools.

**The rules that always run, where they apply:**

- `readable`: probe found nothing cut short or damaged. The message says
  how far it looked (Matroska: the length only).
- `projection_fits_picture`, on each video stream with a projection (V2,
  or V1's `Spherical`): one eye's picture, its pixels' aspect applied,
  is within 1 % of the projection's shape. An equirect is 2 × (1 −
  left − right) / (1 − top − bottom) across its bounds (2:1 for the
  whole sphere), a cubemap's layout 0 is 3:2; mono takes the whole
  picture, top-bottom half its height, left-right (and V2's right-left,
  value 4) half its width. Bounds that crop the whole picture fail, and
  a layout the specification doesn't define. Custom stereo and a mesh
  pass, their shape the file's own. A failure says which stereo mode
  would fit, if one does.
- `v1_v2_agree`, where a stream has both: the same projection and the
  same stereo mode. Players read V2 first.
- `spatial_audio_fits`, on each audio track with SA3D: ambiX (ACN,
  SN3D, periphonic), (order + 1)² channels plus two for head-locked
  stereo, and a channel map that long. Head-locked stereo is the type
  byte's top bit, as FFmpeg reads it; before A1.6 media took that byte
  whole and called a head-locked file not ambiX.

**`youtube_360`**, from YouTube's help pages as fetched on 2026-10-30
(`docs/research/youtube-360-2026-10.md`, which quotes them; fetch them
again before trusting a rule that fails, since they change without
notice):

- `spherical_metadata` and `equirect`: the first video stream has V1
  or V2 metadata, and it is equirect. No page says YouTube takes a
  cubemap or mesh upload. The fix depends on the picture: a camera's
  unstitched recording is stitched first; an untagged 2:1 picture gets
  metadata (the spatial-media injector's, the pages' own tool); anything
  else is exported as 360.
- `container`: MP4, MOV or WebM. Matroska isn't on the supported list,
  so it fails although YouTube may well take it; a Matroska file whose
  streams are all WebM's codecs (VP8, VP9, AV1; Vorbis, Opus) counts as
  WebM, since FFmpeg's demuxer doesn't say which it read.
- `video_codec`: a codec of the supported list: H.264, HEVC, MPEG-1,
  MPEG-2, MPEG-4 Part 2, ProRes, DNxHD/HR, CineForm, and WebM's VP8, VP9
  and AV1.
- `progressive`: not interlaced (field order tt, bb, tb or bt).
- With an SA3D track, `spatial_audio_youtube`: first-order ambiX in 4
  channels, or 6 with head-locked stereo; 48 kHz; AAC in MP4 or MOV at
  256 kb/s or more, Opus in MP4 at 512 (768 with head-locked) or more
  with channel mapping family 2 (from its `dOps` box), or PCM in MOV. A
  rate 1 % under passes, since an encoder set to 256 kb/s averages 255;
  a rate the file doesn't record isn't checked, and the message says
  so. And `one_audio_track`: YouTube uses one, and not spatial beside
  stereo.
- Advice: H.264, 4:2:0, BT.709 for SDR (a matrix that is set and isn't
  BT.709, unless the transfer is PQ or HLG), one of the common frame
  rates (24, 25, 30, 48, 50, 60 and their 1000/1001 forms), AAC-LC or
  Opus, and 48 kHz.
- Not checked, since no page gives a number: resolution, bitrate of the
  video, an aspect beyond the projection's own.

**`flat_16_9` and `vertical`:** `not_spherical` (a flat video tagged
spherical plays wrapped round a sphere; a stereo box alone is flat 3D
and passes), `aspect` (the picture as shown, its pixels' aspect and a
quarter-turn rotation applied, within 1 % of 16:9 or 9:16) and
`square_pixels`.

**`archive`** (amendment 29): `streams_decodable` (no stream this
FFmpeg has no decoder for or can't set up) and `camera_metadata`: an
`.insv` still has Insta360's trailer, a `.360` GoPro's GPMF track, an
`.osv` DJI's metadata track. A file the detector knows as one of those
cameras says which it kept; any other passes, with nothing known to
keep. Advice: a 2:1 picture with no spherical metadata may be 360 that
lost it.

**Words.** Messages and fixes are ours: no file name, tag or FFmpeg
text (rule 4.2), codec names through `text::field`. Fixes are plain
words, never a command. M2's flat and 360 exports will be named in them
once they exist; until then they say what to make ("export it as
equirect with Spherical Video V2 metadata").

**Size.** A result is under `limits::CHECK_BYTES` (2 KiB): the most a
synthetic file fails (HEVC 4:2:2 at 15 fps, tagged top-bottom on a 2:1
picture, head-locked SA3D on 44.1 kHz stereo) takes 1.3 KB. Past the
limit, passed rules lose their messages, then the advice goes, each
with a `result_cut` warning; failed rules are never cut.

**What media gained for it:** probe reads a Matroska or WebM file's
projection and stereo mode from FFmpeg's side data (`AVSphericalMapping`,
`AVStereo3D`), which before A1.6 it ignored, so such files were flat;
a stereo box without a projection is flat 3D, not equirect (detect
called it `EquirectTagged`); SA3D's head-locked bit; an Opus track's
mapping family; `spherical::write::sv3d` for any projection with bounds.
`media/audio.rs` still mixes only 4-channel ambiX for playback, so a
6-channel head-locked file plays as plain channels (M6).

Tests: `crates/agent/tests/check.rs` (a tagged ambiX clip passes
`youtube_360` and `archive`; a 2:1 picture tagged top-bottom, and the
mono that fits; a 4:1 one tagged left-right; SA3D on stereo, and
head-locked SA3D on four channels; an untagged 2:1 clip's fix; a
cubemap's shape and its `equirect` failure; bounds; a Matroska remux;
the flat targets; every one of gen-media's bad
files; an `.insv` without its trailer; the worst file's size; errors),
unit tests in `check.rs` (V1 against V2, YouTube's spatial audio by
codec, container, rate and mapping family, two audio tracks,
interlacing, rotation, anamorphic pixels, the advice, bounds, cutting a
result), `synth/tests/generated_media.rs` (Matroska's projection through
probe, a stereo box alone), and media's unit tests (SA3D's head-locked
bit, `sv3d` with bounds and a cubemap, an Opus `dOps` box).

Rejected: checking resolution or bitrate for YouTube (no page gives a
number, and a made-up one would fail good files); fixes as commands (an
agent would run them, and they would be FFmpeg's, not Spherecut's);
failing a file over advice.

Revisit if: YouTube's pages change (refetch them), or M2's exports
exist (name them in the fixes), or Pat's footage shows a camera file
`archive` misreads.

*Updated 2026-11-11 (review-fix slice):* the decoder now reads a
Matroska or WebM file's projection as probe does (F070). Its stream facts
(`VideoStreamInfo::mapping`) came from an MP4 track's boxes alone, so
every Matroska file got the default mapping, and the still renderer, the
viewer, the raw view's choice and the export rendered a tagged
top-bottom, cropped or posed Matroska equirect whole, uncropped and
unposed, with no warning, though probe and `check` named its layout.
Without an MP4 track, the mapping now comes from FFmpeg's spherical and
stereo side data, through the same `spherical::from_ffmpeg` as probe's.
`synth/tests/generated_media.rs` checks the decoder's mapping of a mono
and a top-bottom remux against the MP4's, and `crates/cli/tests/frame.rs`
renders the top-bottom, left-right, cropped, posed and plain rows of its
warnings test from Matroska remuxes too (st3d's custom layout has no
Matroska `StereoMode`), with the same pictures and warnings.

## D47. The project file: JSON with a schema number

*2026-10-31, M2.1. From `docs/design/m2-plan.md` section 5 and its
amendments. Pat was asked to choose between JSON, RON and SQLite, with
JSON recommended; until Pat answers, this is the working choice, and
another answer changes only `core::project::file`.*

*Updated 2026-11-11 (review-fix slice):* not only `core::project::file`
any more. Another answer also changes the folder's lock and history
records, which `crates/core/src/project/folder.rs` writes and reads as
JSON (the holder line at :374, the history at :623 and :646, the
lock's read at :699); the undo budget, which `history.rs:183` sizes by
each step's JSON length; `docs/cli-json.md`'s `not_project` ("not
JSON", :307) and `malformed_project` ("the JSON pointer", :309); and
M3.9's schema 2 (D68), built on this format. RON could keep the JSON
sidecars and change the project file alone; SQLite would rework
`folder.rs`'s write-the-whole-file-then-rename and its byte hashes.

What, as `crates/core/src/project/file.rs` does it:

- **A `.spherecut` file** is UTF-8 JSON, `{"format":
  "spherecut.project", "schema": 1, "saved_by": "spherecut 0.1.0",
  "project": {...}}`. The format name and the extension are made from
  `core::brand`'s slug (`brand::slug!()`), so a rename changes them in
  one place; files saved under the old name would then need a
  migration. The file is pretty-printed with two-space indents in the
  structs' field order and ending in a newline, so a `git diff` of two
  saves shows the change. Files over 64 MiB are refused unread.
- **`schema` is read first**: a newer one is refused (`newer_schema`,
  "saved by a newer Spherecut (schema 3); this one reads schemas up to
  1"), an older one migrated step by step (none yet). Within a schema
  nothing changes: unknown fields are refused (`deny_unknown_fields`)
  so a typo in a hand edit is caught, which means any new field is a
  new schema with a migration.
- **The readable copies.** A time is `{"exact": "30030/1001",
  "seconds": 30.03}` and an orientation `{"quat": [x, y, z, w],
  "ypr_deg": [yaw, pitch, roll]}`. Only `exact` and `quat` are the
  values; the copies are for people, `jq` and agents. A copy that
  disagrees with its value (more than 1 µs at any time, or 0.001°) is
  refused with where it is and which to edit, so a hand edit of one is
  never silently dropped. `seconds` may be left out, and an orientation
  may be given by `ypr_deg` alone (D33's convention builds it). A time
  holds `exact` and `seconds` only: anything beside them is refused,
  since the typed read would drop it unseen.
- **Floats** are written shortest-exact and read with serde_json's
  `float_roundtrip` (turned on for the workspace), so every `f64` loads
  back bit for bit; a quaternion within 1e−12 of unit length is not
  normalised again.
- **Media paths** are written relative to the file's folder, made from
  path components (`/v/clips/a.mp4` from `/v/projects` is
  `../clips/a.mp4`), and read back against the folder the file is in;
  an absolute path in a file is read as it is. `..` is resolved
  lexically, without following links, so where a folder on the path is
  a symlink `..` can name another folder than the OS would. That is on
  purpose: a project folder moved or copied with its media keeps
  working. A project's own paths are lexical already (adding media and
  the untitled project make them so; `validate` refuses `.` or `..`),
  so a save and a load give the same project. A project file reached
  through a symlink is written where the link points, and its relative
  paths are from that folder, on save and load alike. A path that isn't
  UTF-8 can't be saved (`PathNotUtf8`).
- **Media that moved or changed** doesn't stop a load: `media_status`
  says per file whether it is there, and whether its size and the
  FNV-1a 64 of its first MiB match the fingerprint taken when it was
  added (the video's own numbers wait for a probe, in the media crate).
- **Saving** goes through `TempFile` and `persist_replace` (D16): a crash
  leaves the old file or the new one, never half of one.
- **Codes** for A2: `not_found`, `io`, `too_large`, `not_project`,
  `newer_schema`, `malformed`, `invalid`.

`crates/core/tests/data/schema1.spherecut` is a checked-in file with
something of every kind in it; a test loads it and checks that saving
the same project writes it byte for byte, so a format change fails a
test until it gets a schema number and a migration.

Why JSON: agents and `jq` read it, it diffs, serde writes it, and it
needs no new dependency. RON reads better by hand but no agent tool
reads it; SQLite would make saves incremental and undo history cheap to
keep, which a project of a few MB doesn't need yet.

Revisit if: Pat chooses otherwise, M5's timelines make files large
enough for saves to be slow, or A2's saved history wants a database.

*Updated 2026-11-13 (M3.9, D68):* schema 2. `SCHEMA` is 2, and the
schema check takes 1 and 2: a schema 1 media has no `source`, which
`#[serde(default)]` reads as equirect, all that a step that can't
probe could give, so schema 1 needs no migration step of its own and
`from_json` keeps its second parse of the text, with its line and
column. A schema 2 media without `source` or `caps`, or with either
null, is refused (`invalid`, naming the media's id and path) by a
check on the `Value` beside `check_times`, so a file cut short or
edited never reads as equirect or uncapped by default; a file marked
schema 1 whose media hold either key is refused as edited or
mislabelled, since schema 1 never wrote them (the M3.9 review's N1
and N3). `schema1.spherecut` loads unchanged and is never rewritten
(the review's F063); `schema2.spherecut`, an equirect media and a
camera's pair with a nadir cap, is the current schema's fixture,
which `SPHERECUT_BLESS_PROJECT=1` rewrites. The file is still JSON,
this entry's working choice: the format's Open card is Pat's, and was
checked before M3.9 began (the plan's risk 15); another answer now
reworks schema 2's sources too. Also from M3.9, the file layer: a
project file's own folder is the one the kernel finds it
in (`fs::real_file`: links at the path's end followed, the folder
that holds the file resolved physically), on save and load alike, so
a project in a linked folder reads its `../clip.mp4` beside the real
folder (F031, which `a_project_in_a_linked_folder_renders_its_media`
holds through `spherecut render`). On save, each media path is first
named as near that folder as its folders' real paths let it be
(`fs::name_near`). Each existing folder of the path, resolved
physically with the rest kept as named, gives a candidate name; the
one that shares the most components with the project's folder wins,
and on a tie the one resolved least, the path as given first. The
clip's own name is never followed, and a missing folder gives no
candidate. So a clip named through a linked ancestor of the project's
folder is stored from where it is (`clip.mp4`, not a path that climbs
to the root and back; the M3.9 review's R8), and one in a folder
linked within the project's, footage on another disk, keeps the link's
name (`footage/f.mp4`), so the folder moved with its media, or with
its link, keeps working; `file::save` and the GUI's
`ProjectFolder::of_file` save so, and media paths are read back
lexically from the folder, as above. `file::load` opens without
waiting, and refuses a path that isn't a regular file, and text that
isn't UTF-8, as `not_project` (F034).

*Updated 2026-11-14 (M3.7's first commits, F055):*
`SPHERECUT_BLESS_PROJECT` is read by `testkit::bless`'s one rule for
every variable that blesses: unset, empty and "0" are off, and any
other value is on. So `SPHERECUT_BLESS_PROJECT=0` no longer rewrites
`schema2.spherecut`, as it did while the fixture's test read the
variable by its presence. `cargo xtask check`, `hw-test` past
`--list`, and `compat` with `--test` (which runs the Tier 1 suite;
the M3.7 review's R2), refuse to start while it or
`SPHERECUT_UPDATE_GOLDENS` is on, naming it, and compat's Tier 1 tests
run with both removed.

*Updated 2026-11-28 (M3.6's first commit, F021):* schema 3. `SCHEMA`
is 3 and the schema check takes 1, 2 and 3. Schema 2 differs from
schema 3 in one word of a dual-fisheye source's geometry (D68's note
of this date), so its migration is a check on the `Value` beside
`check_sources` (`check_translations`), and what passes it the typed
read takes as it stands, with its line and column. `schema3.spherecut`
is the current schema's fixture, the one `SPHERECUT_BLESS_PROJECT=1`
rewrites; `schema2.spherecut` is frozen as `schema1.spherecut` is, and
`a_schema_2_file_migrates_to_schema_3` holds that it loads as the
project it was saved from and saves as the schema 3 fixture. A media
without `source` or `caps` is refused in a schema 2 file and a schema
3 file alike.

## D48. The project model and `Edit`

*2026-10-31, M2.1. From `docs/design/m2-plan.md` sections 3 and 4 and
their amendments. Updates D28.*

What, as `crates/core/src/project/` has it:

- **The shape** is M5's timeline: a `Project` holds media, sequences
  (each with a rate, an output, export settings and tracks of clips)
  and look-at targets. A clip has its media, its trim (`source`, the
  source's [start, end) in its own time), its place in the sequence
  (`at`), markers and its view (three key tracks: orientation, field of
  view in degrees, projection; and the orientation mode). A projection
  key holds a `LensShape`, a projection or a morph `{from, to, morph}`
  between two (D50), so a half-morphed view can be keyed. A target
  belongs to one media (`media`) and its path is in that media's time,
  so with M5's several media it still has one time base; an aim key's
  target must be in its clip's media, and `remove_media` is refused
  while a target is in it. M2's limits
  are checked, not built in: one sequence, one video track, one clip at
  0, so M5 widens limits rather than changing the format.
- **Keys and markers are in the source's time**, so a trim never moves
  them off the moment they were set on (markers were planned in
  sequence time; that would shift them on every trim of the in point).
- **Ids** are typed `u64`s from the project's one counter, never reused
  (undo never lowers the counter), below 2^53 so JSON holds them. In an
  edit from outside, a new thing's id is 0 (or left out) and `apply`
  gives it; a nonzero one is `id_given`. Undo and redo bring things
  back with the ids they had.
- **`Edit`** is one serde enum tagged `op`, naming ids: `add_media`,
  `remove_media`, `add_clip`, `remove_clip`, `set_trim`, `set_output`,
  `set_rate`, `set_export`, `add_key`, `set_key`, `remove_key`,
  `set_keys` (a whole track), `set_orient_mode`, `set_view_path` (A2's
  many keys in one edit), `add_marker`, `set_marker`, `remove_marker`,
  `add_target`, `set_target`, `remove_target`, `rename`.
- **`Project::apply(&[Edit])`** works on a clone, applies each edit and
  validates the project before the next, and swaps the clone in only
  when all pass, so a refusal changes nothing (revision included) and
  names the edit's index, its `op` and a code (`not_found`, `in_use`,
  `exists`, `last_key`, `out_of_range`, `invalid`, `limit`,
  `id_given`). On success the revision is one higher and `Applied`
  holds the edits as applied (ids filled in) and their inverse. No I/O.
  The project's fields are private: nothing else can change it.
- **`validate`** holds the rules: ids unique and below the counter,
  references resolve, the trim inside the source with start before end,
  keys in strictly increasing time inside the source (in seconds as an
  `f64` too, since the spline divides by the gap), at least one key a
  track and at most 10,000, a field of view from 10° to 360°, spin only
  on a view's orientation keys (not a target's) and at most 8 turns,
  aim keys at targets that exist, names under 200 characters without
  control characters (an untitled project's name, from a file name,
  has them made spaces), rates up to 240 fps, output sizes from section
  8.1's list, media paths without `.` or `..`, and the revision at most
  2^53.
- **`History`** keeps up to 1,000 steps, each with a label, an origin
  (`user` or `agent` by name), the edits and inverse, and the revisions
  before and after; undo and redo are new revisions. It serializes and
  deserializes (checked on load: the cursor within the steps, the steps
  within the limit, a limit of at least 1) for A2's saved history; M2
  doesn't save it. A `Gesture` (a
  drag) previews each frame from the project as it was when it began
  and ends as one step, or is cancelled back to the start.
- **core depends on sphere and glam** (D28 updated): the model holds
  `Projection` and quaternions, and sphere has never depended on core.
  `MIN_HFOV_DEG` moved from the app to sphere, for `validate`.

Tests: every variant applied, undone, redone, read back from JSON and
refused with its code (`tests/project_edits.rs`); property tests of
random steps of valid and invalid edits (undo of all gives back the
original, redo the same states with the same ids, a refused step
changes nothing, no id ever names two kinds of thing, save then load is
equal, history saved and loaded is equal) and of gestures
(`tests/project_props.rs`), run at 100,000 cases before a merge; a
property test that mangled files load or are refused with a code, never
a panic (`tests/project_file.rs`); and `apply` on a track of 10,000
keys.

Why: PLAN's M2 and A2 ask for exactly this, and one path for every
change is what lets an agent's edit, the GUI's and undo be checked by
the same code.

Revisit if: M5 needs edits that move many clips at once faster than a
clone a step allows, or A2's saved history needs more in a step.

*Updated 2026-11-13 (M3.9, D68):* a media holds a `source` and
`caps` (D68), and the file holds sphere's rig types: `Geometry` and
every type it holds, `LensCalib`, `CalibTerms`, `Tune` and `LensTune`
derive serde in sphere, with snake_case names and unknown fields
refused, and core reads them as they are; sphere still depends on no
crate of ours. Two of their forms settle what the review asked of
schema 2 before M3.6 merges (F021, and U13 with F041). The geometry's
`tz` is `TzSign`, written `"as_stored"` or `"negated"`: M3.6 may
replace it by a translation convention (as stored, or the camera
centre −Rᵀt), and hadn't merged. The snapshot keeps field 27's offset
as `window_offset` beside `window` ([0, 0] on the X5), stored and
unread until M3.6 says whether U13's circle check needs it. A new form
for either is schema 3, with a migration. `Edit` has 24 ops,
`set_source`, `set_stitch` and `set_caps` after `rename`, each
applied, undone, redone, refused and read back in
`tests/project_edits.rs`; `stitch_edits_undo_and_save`
(`tests/project_props.rs`) applies and undoes random tunes, sources
and caps through them and saves and loads the result, at 100,000
cases before a merge. `validate` holds D68's rules.

*Updated 2026-11-28 (M3.6's first commit, F021):* the geometry's `tz`
is a `TranslationConv`, written `"as_stored"` or `"camera_centre"`,
and `TzSign` is gone: schema 3, with schema 2's migration (D68's note
of this date). `window_offset` is as it was, stored and unread: the
image circle left reading D out on footage (U13, D64), so nothing in
M3.6 needs it and the snapshot keeps no new form.

## D49. Rendering for export: the output frame, equirect output, the YUV pass and motion blur

*2026-10-31, M2 slice M2.3. From `docs/design/m2-plan.md` section 7,
its amendment 2 (items 5, 6, 13, 17, 18, 26 and 34) and amendment 4,
which records where the code differs. Updates D31. M2.4's export and
M2.5's `spherecut render` and `frame --project` build on it.*

What, as `crates/render` does it:

- **A key's FOV is the output frame's** horizontal field of view, D33's
  `hfov` with `p.x = ±1` at the output's left and right edges, so what
  is keyed is what is exported whatever the viewer's size. A view may
  carry a `Framing`: a rectangle in the target's pixels that the lens
  spans, and a dim factor for the rest of the target, where the same
  lens goes on past the frame's edges with its linear light multiplied
  by the factor (0.4 in the reframer, section 7.1). A view without one
  is framed by the whole target, as in M1, and renders the same to the
  bit. The projection uniform gains the rectangle and the factor.
- **Equirect output**: a view's `out` is `Lens` or `Equirect`. In
  equirect, pixel `(x, y)` of a `w × h` target is the direction at
  longitude `(x + ½)/w · 2π − π` and latitude `π/2 − (y + ½)/h · π`
  (D33's convention), turned by the output's orientation (`world = q ·
  view`), with the LOD from the same central differences as the lens.
  The clip's keys don't move an equirect output.
- **The YUV pass** (`shaders/yuv.wgsl`, `YuvConverter`): a compute pass
  from the linear `Rgba16Float` target to the encoder's planes in a
  storage buffer, each invocation writing one 32-bit word. Per pixel the
  sRGB OETF (the encode pass's curve, so an export matches the viewer),
  then BT.709's matrix in limited range (16 to 235 and 16 to 240, ×4 at
  10 bits); chroma 4:2:0 sited left, taps ¼ ½ ¼ about the even column
  (clamped at the edges) on the encoded values, the two rows averaged;
  every code rounded to the nearest, ties to even. Four layouts: NV12
  and P010 (the code in a `u16`'s top 10 bits) for VA-API, I420 and
  I010 (the low 10 bits) for the software encoders. Each plane's rows
  are padded to 256 bytes with zeros. Widths must be multiples of 4 and
  heights even (`YuvShape::new` refuses others); every preset is.
- **Motion blur** (`blur.rs`, `shaders/blur.wgsl`): a frame averages
  `n = clamp(⌈s / 1.5⌉, 1, 64)` views, where `s` is the largest
  distance, in output pixels, that the frame's centre, corners or edge
  midpoints move between the views at the shutter's two ends (180°:
  half a frame, centred on its time). Points a view can't show are left
  out, and equirect measures across its seam the short way. The views
  are at the middles of `n` equal parts of the shutter. Each is
  projected into the target and added into a storage buffer of
  `vec4<f32>`; then the mean goes back into the target as its nearest
  half, which the encode and YUV passes read as they read any frame. A
  frame that would need more than 64 renders 64 and says so
  (`FrameViews.capped`, the export's `blur.capped`).
- **One source for a frame's views**: `render::output::frame_views`
  gives an output's size and the views of the frame at a time, from
  `ViewAnim::at`, with blur or without. `StillRenderer::render_blurred`
  (an image) and `render_yuv` (the encoder's planes) take those views,
  and so will the export, so the parity reference renders the same
  frame the export does. `frame --project` (M2.5, D51 has it) and A2's
  `compare` go through them.
- **The filter**: the export and its parity reference sample with the
  viewer's default, the anisotropic filter where the GPU has it and the
  isotropic one where it doesn't, so an export looks as it did when it
  was keyed. The goldens and the CPU reference stay isotropic, which is
  defined to the bit.

Tests: `crates/render/tests/yuv.rs` (the pass against its f64
reference on every 8-bit code and a 10-bit ramp, in all four layouts,
equal but where the reference lies within 0.01 codes of a tie, with
the padding zero; the layouts hold the same codes; an equirect render
at the identity of a source with 8×8 blocks comes back to the source's
codes, luma everywhere and chroma inside the blocks, measured exact
where D31 allows a code, and equals the CPU's codes of the render's own
linear target everywhere); `render.rs` (a portrait frame in a landscape
target against the CPU reference at 52.9 dB, the frame over the whole
target equal to the plain view, the dimmed part the undimmed part's
light × 0.4 within a half's step, and the control that the framed view
is far from the plain one); the unit tests of `blur.rs` (the count and
the cap, the times, a pan, a roll and a zoom each blur) and `output.rs`
(the keyed view for flat, the fixed one for equirect, one view without
blur or movement, 36 views for a 90°/s pan at 1080p, 64 and capped at
180°/s); and the goldens (D32): `equirect_identity` (0 codes from the
flat pass), `equirect_yaw90` (the identity's columns a quarter on, 0
codes; the wrong way 255), `equirect_roll30`, and `blur_pan` (the grid
panning at 360°/s at 30 fps, 21 views, against the CPU's mean of the
same views; the frame's middle view alone is 20.3 dB from it, half the
views fails the stored-image rule, and a still view blurred is the
still view to the bit). Tier 2's `yuv_on_gpu_matches_reference` runs
the pass and the round trip on each GPU, and amendment 2 item 34 has
odin run it and the goldens on RADV before M2.3 merges. odin did on
2026-10-31 at a271c55, and both pass (`hw-reports/odin-a271c55c5f.md`):
the goldens are 58.87 to 59.34 dB from the CPU reference against floors
of 49.01 to 53.98 (blessed on lavapipe at 52.02 to 56.99), the wrong-way
yaw control 255 codes out and `blur_pan`'s half-views control at
51.47 dB; the YUV pass equals its reference exactly in NV12, P010, I420
and I010.

Why:
- **The frame's FOV, not the viewer's**: a FOV tied to the viewer's
  size would export a different picture from a different window; the
  output frame is the one thing the key and the file share.
- **Dim, not black, past the frame**: a reframer is mostly about what
  is just out of shot; every reframer checked shows it.
- **The YUV pass on the GPU**: a 4K frame on the CPU is 8.3 M pixels
  of OETF, matrix and chroma filter per frame; the GPU has the frame
  already, and the encoders read planes.
- **Four layouts**: VA-API's encoders take NV12 and P010, libx264,
  libx265 and SVT-AV1 take `yuv420p` and `yuv420p10le`. Writing each
  encoder's own layout means no swscale between the pass and the
  encoder. 256-byte rows are wgpu's copy alignment and a multiple of
  FFmpeg's frame alignment, so the planes copy into an `AVFrame` one
  row at a time.
- **Ties to even** as the encode pass rounds, so a PNG of a frame and
  its exported codes come from one rule.
- **Blur's mean back into the f16 target** (the plan had the YUV pass
  read the sum divided by `n`): one YUV pass and one encode pass for
  every frame, blurred or not, so `render_blurred` gives a PNG with no
  second path; the cost is rounding the mean to a half, the rounding
  every unblurred frame has.
- **A storage buffer, not a storage texture** (amendment 2 item 18):
  read-write `Rgba32Float` storage textures, and blending into
  `Rgba32Float`, are adapter features; a buffer works on any Vulkan
  device wgpu runs on.
- **The edges, and 64** (item 17): a roll or a zoom barely moves the
  centre but moves the edges; 64 views covers a 96-pixel smear, beyond
  which a frame is a blur either way.

Revisit if: an encoder needs 4:2:2 or 4:4:4 (M7's intermediates), the
export goes HDR or BT.2020 (M7 replaces the OETF and the matrix), a
preset needs a width that isn't a multiple of 4, or exports with blur
are too slow (each view is a whole projection of the frame).

## D50. Keyframes and interpolation: Level by default, one scalar spline, Free on SO(3)

*2026-10-31, M2.2. From `docs/design/m2-plan.md` section 6 and its
amendment 2, and `docs/research/m2/keyframes.md` (its figures come from
the scripts beside it). PLAN says orientation is interpolated on SO(3);
Pat was asked whether Level or Free should be the default, with Level
recommended. Until Pat answers, Level is the working choice; keys are
quaternions either way, so another answer changes only the default
`OrientMode`, not the file.*

What, as `crates/sphere/src/spline.rs` and
`crates/core/src/project/anim/eval.rs` do it:

- **One scalar spline** for every number that is keyed: cubic Hermite
  per segment, non-uniform Catmull–Rom slopes, and Fritsch–Carlson's
  limit (slope 0 where the chords reverse, |slope| ≤ 3× the smaller
  chord's), which keeps monotone keys monotone: pitch never leaves its
  keys' range, and keys 0/90/90/0 hold at 90 instead of reaching 101.
  The limit is continuous in the keys.
- **Eases** are per key and per side: `Smooth` (the spline's slope),
  `Linear` (the chord's) or `Stop` (zero), and `hold` (keep the value,
  jump at the next key). `Smooth` with no neighbour is `Stop`, unless
  the key brings its own rate (an aim key's target). The presets are
  Smooth, Stop, Linear, Arrive slowly (Stop, Smooth), Leave slowly
  (Smooth, Stop) and Hold. A key is C¹ when both its sides are Smooth or
  both Stop.
- **Level** (the default): each key's yaw, pitch and roll (D33) are
  interpolated as numbers by the scalar spline; yaw takes the short way
  plus the segment's whole turns, roll the short way, pitch as it is,
  clamped to ±90° (an aim key's rate beside a target falling from the
  top could carry it past and tip the view over); the view is
  `Ypr::to_quat` of the three. A pan between level keys keeps the
  horizon level.
- **Free**, per clip: Kim–Kim–Shin's cumulative cubic Hermite on SO(3),
  fed non-uniform Catmull–Rom angular velocities. The velocity is
  scaled by max(0, cos θ) of the angle between the chords, then capped
  at 3× the slower chord, so a sharp corner slows the camera (to a stop
  at 90° or more) and a tiny move of a key never switches between full
  speed and a stop. The middle turn is the chord's, less the ends'
  turns, whole turns and all, with a small correction rotation after it
  (not one rotation on the branch nearest the chord: near a whole turn
  that branch's axis is ill-conditioned, and a 0.001° move of a key
  moved the view 0.05°). It passes through every key and is C¹
  wherever a key's sides match, at any spacing. Linear–Linear is slerp
  and Stop–Stop slerp at smoothstep, exactly.
- **Spin** is a signed count of whole turns on the segment after a key
  (at most 8), one rule in both modes (`spline::spun`): spin n adds n
  whole turns the way the short way goes, so a negative spin goes the
  other way round and −1 is the long way. Level adds them to yaw's
  short way; Free adds them about the short rotation's axis. With equal
  ends (no short way) they turn right: Level's yaw increases, Free's
  axis is −Y (D33's yaw to the right is a turn about −Y), so keys that
  differ only in yaw turn the same in both modes and switching modes
  keeps the way a spin goes. (Until M2.9 Level always added +2πn and
  Free turned about +Y: a leftward segment's spin 1 went right in Level
  and left in Free.) `follow_spin` sets the spins a drag needs so that
  carrying a key past 180° from its neighbour keeps the path going the
  way it went, in the curve editor and in the viewer alike (a drag on a
  key, one undo step with its spins).
- **Field of view** is the scalar spline on ln(degrees), so a zoom is
  nearly even in apparent size.
- **Projection keys** hold a `LensShape` (D48): a projection, or a morph
  of two. The shapes are places on a loop (rectilinear 0, fisheye 1,
  stereographic 2, period 3), the track is the scalar spline over that
  place the short way round, and the result is a two-way `Lens`. Stop
  on both sides is smoothstep; equal shapes hold.
- **Look-at**: a target is a path of (yaw, pitch) keys in its media's
  time (D48), yaw the short way, pitch clamped to ±89° for aiming (rate
  0 while clamped). An aim key's rate is the target's, analytically:
  the spline slopes in Level, turned into an angular velocity with
  `Ypr::omega` in Free. An aim key keeps aiming before the first key,
  after the last and while it holds; between two aim keys on the same
  target the view follows the target, with roll from the scalar spline.
- **Evaluation**: `ViewAnim::at(t, targets)` gives the orientation and
  the `Lens`, by a binary search and one segment's formula, in under
  5 µs a call.

Tests: `crates/sphere` unit and property tests of the splines (keys
hit, Linear is slerp, Stop is smoothstep, monotone keys stay
monotone); `crates/core/tests/view_eval.rs` (the horizon, ends and
holds, spin, the zoom, the morph, keying a half-morphed view, targets
and their pitch clamp, Level's ±90° beside an aim key, spin the same
way in both modes, sticky spin, the 5 µs bound); and
`crates/core/tests/view_props.rs`, property tests at 100,000 cases
before a merge, in both modes: keys hit within 1e−9 rad, no flips, C¹
where sides match (second-order one-sided differences, within 1e−5 of
the speeds), spin turns, Linear Free is slerp, Level keeps level, sticky
spin moves nothing far, a 1e−3° move of a key moves the path by at most
50× that (pans and tilts at right angles included), aim keys follow
their target, and evaluation is the same bit for bit after save and
load.

Why:
- **Level**: slerp between level keys tilts the horizon whenever yaw
  and pitch change together: (0°, 0°) to (90°, 30°) has roll −6.5° at
  its midpoint, (0°, −30°) to (120°, 30°) −17.6°, and (0°, 0°) to
  (170°, 60°) −31.1°, 32.5° at worst. Every reframer checked (Insta360
  Studio and app, GoPro FX Reframe, Reframe360XL, Fusion's PanoMap)
  keys the angles as numbers.
- **Not squad**: with keys 0.2 to 3 s apart its angular velocity jumps
  at a key by up to 2.03× the larger chord speed, the speed changing
  14× across it. The De Casteljau form of the same Catmull–Rom spline
  breaks C¹ when a control rotation passes 180° (24 of 300 random
  tracks with keys up to 120° apart).
- **The continuous limit**: the first rule (stop when the chords turn
  back) moved a path by 6.87° for a 0.02° change of a key on a
  pan-then-tilt; the cos factor moves it by 0.020°.

Revisit if: Pat chooses Free as the default; someone needs per-segment
modes or tangent handles in yaw, pitch and roll (they need the
angle-rate Jacobian, singular at the poles); or M9's tracker output
needs smoothing, for which an approximating C² spline suits better than
one through every key.

*Updated 2026-12-01 (M3.11's fix round, R2):* Free's "small correction
rotation" after the middle turn is small only while the segment's ends
turn near the chord. An end that leaves near its 3× cap far off the
chord makes it a half turn or more (in the case found, key 1 leaves at
6.36 of its 6.83 rad/s, 72° off the chord). From M2.2 (merged in
a9d7028) the correction was the short way's log, whose axis flips as
the rotation passes a half turn, so a tiny move of a key could turn
the segment the other way round: core's `view_props`
(`sticky_spin_moves_nothing_far`, seed `cc 4f63342b`) carried key 2
from 179.995° to 180.005° with `follow_spin`'s spin of −1, and the
view moved 179.997° at 0.8145 s, 1435 of the property's 2001 samples
past its 1° (the first, 1.017° at 0.168 s, is the one unit (d)'s run
reported). The viewer and the export both evaluate `ViewAnim::at`, so
both showed it.
`spline::rotation_hermite` now signs the keys' relative rotation as
the chord's own `exp` (whole turns and all), so the correction is none,
not a whole turn, when the turns share an axis, and takes the
correction's log on SU(2) with its winding (its angle in [0, 2π]),
which keeps its axis past a half turn: the same drag moves the view
0.012°. A segment whose correction is at most a half turn evaluates
bit for bit as before (199,671 of 200,000 random segments in the
review's probe); Linear–Linear is still slerp, Stop–Stop slerp at
smoothstep, and C¹ at the keys is unchanged. Only near a whole turn is
the correction's axis ill-conditioned (1 of those 200,000 segments
carries one past 330°). Plan section 6.6's 1° bound stands.
`crates/core/tests/view_eval.rs`'s
`a_correction_past_a_half_turn_moves_with_its_key` holds the seed's
case, with the same drag without its spin as its control, and the seed
is in `view_props.proptest-regressions`. Whether Free should cap the
ends' turn off the chord, so that the correction stays small, is an
open question.

## D51. `spherecut render`: the export from the command line, one envelope a line

*2026-10-31, M2 slice M2.5. From `docs/design/m2-plan.md` section 9 and
its amendment 2 (items 5, 25, 32, 40). Updates D27. `docs/cli-json.md`
is the contract, with a test for every field; this says why it has the
shape it has, and where it differs from the plan.*

What:

- **`spherecut render PROJECT -o OUT`** exports the project's one
  sequence through the export crate's handle (D52), the same one the
  app's export window and A2 will drive. Each flag overrides one stored
  setting for this run and is never saved: the plan's `--preset`,
  `--codec`, `--encoder`, `--quality`, `--range`, `--draft`, `--audio`,
  `--motion-blur` and `--overwrite`, and three more: `--eight-bit`
  (section 8.3's forced 8 bits), `--decoder auto|software` (item 25)
  and `--adapter`, as `frame` has them. `--preset` and `--range` go
  through the project's own edits, so its rules (a preset is a listed
  size, a trim has frames) hold for flags as for the window.
- **The run, in order**: the command line (exit 2); the output, refused
  before any work if something is there and `--overwrite` isn't given,
  and a directory, pipe or device either way (exit 1, as `frame`); the
  project, whose load errors keep their codes (`not_found`,
  `not_project`, `malformed_project`, `invalid_project`,
  `newer_schema`, exit 1), and its clip's media (`media_offline` with
  the path, exit 1; a file whose size or head changed is the warning
  `media_changed`); the flags; the SIGINT handler and the GPU (`no_gpu`,
  exit 3); the export's own refusals; then the export.
- **Every line under `--json` is a whole D27 envelope** of schema
  `spherecut.render/1`, and `result.event` names it: `start` once,
  `progress` at most once a second, and `result` last. A run that fails
  ends instead with the error envelope (`ok` false, no `result`), as
  every command's failure does, so the last line is always the run's
  document. The plan had `event` and the fields at the top level of
  each line; keeping D27's envelope means every line parses as any
  other command's document, and a reader that wants only the outcome
  needs no special case. `frames_done` never goes down, even when a
  hardware encoder that failed in its first second starts over in
  software: the counter is the most muxed by any try.
- **Exit status** as `frame`'s (D27): 0; 1 for a failed export, a
  failed check, a project that won't load and a disk that fills; 2 for
  usage; 3 for a GPU or encoder the run needs and hasn't (`no_gpu`,
  `no_encoder`, and `--encoder vaapi` failing with `hw_unavailable`,
  `hw_unsupported` or `hw_failed`, while `auto` goes on in software and
  says so in `fallback`); 4 for Ctrl+C (`cancelled`). A range outside
  the sequence is `out_of_range` (exit 1), as `frame`'s `--time` past
  the end is, where the plan said usage: the range parses, it just
  isn't in this project; a range that doesn't parse is usage (2).
- **New codes** (D27's list, each with a row in `cli-json.md`): the
  export's failures by stage (`decode_failed`, `render_failed`,
  `encode_failed`, `mux_failed`, `metadata_failed`, `check_failed`,
  `io_error`), `cannot_export`, `no_encoder`, `no_space`, the project
  file's, and warnings with codes (`media_changed`, `h264_level_6`,
  `audio_encoded`, `audio_ends_early`, `no_audio`, `ambix_not_turned`,
  `free_space_unknown`). A code may have digits after its first letter
  (`h264_level_6`).
- **Nothing is left at `-o`** by Ctrl+C, a failure, a panic on any
  thread (the hook sets a flag the loop reads, and the export is
  cancelled, exit 1) or a full disk. A write the disk refuses (`ENOSPC`,
  `EFBIG`, `EDQUOT`, `EIO`, `EROFS`) in a packet, the MP4's header or
  trailer, or the last pass is `EncodeError::Write`, the file's error
  (`io_error` with the output's path), and never an encoder's fault, so
  it never sends `auto` on to software.
- **Tests** (`crates/cli/tests/render.rs`, on lavapipe): the lines in
  order with their fields, every field of every line against the
  document both ways, a file in the way with and without `--overwrite`,
  each project failure, ranges without frames, VA-API without a device
  (exit 3) and `auto` falling back, panics on the main and a worker
  thread, Ctrl+C after the first progress line (exit 4 within 2 s), and
  a real full disk: the render runs in a user and mount namespace of
  its own (`unshare --user --map-root-user --mount`) on a 128 MB tmpfs,
  which the test fills through `/proc/<pid>/root` after the first
  progress line, and only the filler is left. Where the box doesn't let
  a user mount, it says so and the export's own test of a disk that
  fills part way (an injected `ENOSPC` at frame 5) still runs.

Why not `RLIMIT_FSIZE` for the full disk: lavapipe keeps its heap in a
memfd it grows with `ftruncate` (about 64 MiB and up), so a file size
limit below that kills the process with `SIGBUS` before the export
writes its file. A tmpfs of the test's own fills only the output's
folder.

**`spherecut frame --project P -o OUT.png`** (amendment 2 item 5, D49):
the sequence's frame at `--time` or `--frame` as the export renders it,
before its encode, so a person or an agent can look at what `render`
will write without writing it.

- **Sequence time.** `--time T` is from the sequence's start, and shows
  the frame on screen then, the last that starts at or before it (frame
  ⌊T · rate⌋); `--frame N` counts at the sequence's rate. At or past the
  sequence's end is `out_of_range` (exit 1), as `render --range` is.
  Frame N shows the source frame at `in + N / rate`, the one the export
  holds for it.
- **The project's view, size and filter.** The views are
  `frame_views`'s at that source time, with the sequence's motion blur,
  at the output's size; the filter is the export's, anisotropic where
  the GPU has it. So the view flags, `--size`, `--filter`, `--equirect`,
  `--stream` and `--reference` are usage errors with `--project`, and a
  FILE is too. The decoder flags, `--depth`, `--adapter`, `--zero-copy`
  and `--overwrite` keep their meaning.
- **Loaded as `render` loads it**, with the same codes: the project's
  load errors, `media_offline`, and `media_changed` as a warning.
- **The result** is `frame`'s, with `requested` in sequence time,
  `frame` the source frame shown, `view` the keyed camera at that time
  (`projection` `equirect` and `fov` 360 for a 360 output, turned by
  the output's orientation), and one new field, `sequence`: the
  project, the sequence's frame, the output kind, the views averaged
  and whether blur capped them. Null without `--project`, which keeps
  the frame/1 schema (fields are only added).
- **Through the CLI, the parity sample**: `crates/cli/tests/render.rs`
  exports a panning project with `render` and compares `frame
  --project`'s PNG, its luma made as the YUV pass makes it, with the
  file's decoded frame 7: 51.6 dB and SSIM 0.9974 on lavapipe with
  libx264 at the high preset (floors 48.5 dB and 0.994), and 18.4 dB
  for frame 6 against it, the control. `--time 0.25` is the same PNG
  to the byte, and with motion blur on, the frame has several views.
- `Still::render` (agent) and `StillRenderer::render_imported` and
  `render_copied` take a frame's views, as `render_blurred` and
  `render_yuv` do (D49), so zero copy and path B blur too.

## D52. The export pipeline: presets, encoders, the MP4 in one last pass, audio cut to the sample, parity floors and the job handle

*2026-10-31, M2 slice M2.4. From `docs/design/m2-plan.md` section 8,
its amendment 2 (items 4, 7, 8, 10, 24, 27, 28, 31, 32, 53),
section 9's checks, and amendment 5, which records where the code
differs. Updates D4, D16, D17 and D28. M2.5 adds the VA-API
encoders, the encoder order and fallback, the decode path and
`spherecut render` (D51); "M2.5" below says what that changes.*

What, as `crates/export` does it:

- **The crate.** `spherecut-export` depends on core, sphere, media and
  render, and is `#![forbid(unsafe_code)]`: what needs FFmpeg's C API
  is in media. `Export::start(ExportJob)` checks what needs no work (the
  output is a preset, the trim has frames, the encoder exists, nothing
  is at the output unless the job overwrites it) and starts the job's
  thread; the handle gives `progress()` (frames muxed, only increasing,
  the total, fps over the last 2 s, elapsed, the time left, the encoder,
  and the last pass's bytes once it starts), `cancel()` and
  `wait(timeout)`, which hands back the `Report` (frames, duration,
  size, rate, codec, encoder, 10-bit, the audio track, bytes, frames
  whose blur was capped, warnings, the checks passed) or the
  `ExportError`. cli's `render`, the app's export window and A2 all
  drive this one handle (amendment 2 item 32).
- **Three threads** joined by bounded channels (2 decoded frames and 2
  rendered ones ahead), stopped together by one `StopSource`: decode
  (software in M2.4; M2.5 chooses the path, below),
  holding each source frame for the output frames it covers; render,
  the clip's keyed views through `StillRenderer` and the YUV pass into
  the encoder's planes (D49); and encode and mux on the job's thread,
  which owns the writer and encodes the audio between frames. The frame
  plan is exact: `ceil(length × rate)` frames at `in + n/rate`, each
  showing the last source frame at or before its time, so 29.97 fps
  and VFR sources export at the sequence's rate. A frame the decoder
  can't give, or one it concealed, fails the export with its time.
- **Presets** are section 8.1's table: 12 flat sizes (four aspects at
  1080, 1440 and 2160) and 3 spheres, the bitrate scaled by rate/30,
  by 0.7 for HEVC and 0.6 for AV1, and by the aspect's pixels. No
  preset needed more bits: every parity floor below is far above PLAN's.
- **Software encoders**: libx264 CRF 18/21/24 at `medium`, libx265
  20/23/26 at `fast`, libsvtav1 28/32/36 at preset 8, by quality. VBV
  `maxrate` is 1.5× the preset's bitrate and `bufsize` 2 s of `maxrate`,
  without which x264 and x265 ignore the cap (amendment 2 item 24).
  Both write how they were set into their streams, and a test reads
  `vbv_maxrate`/`vbv_bufsize` (x264) and `vbv-maxrate`/`vbv-bufsize`
  (x265) there at the preset's values, which a cap without a buffer
  doesn't give, and holds the file to the estimate below. The synthetic
  clips don't reach the cap at CRF (a noisy grid at 1:1 1080 High made
  9.4 Mb/s under x264's 10.8 and 2.3 under x265's 7.6), so the size
  half is a bound, not a measure of the cap; the stream's own record is
  what fails without the buffer (with `bufsize` taken out, the test
  fails at x264's). A
  keyframe every second (the rate's whole frames), closed GOPs
  (`open-gop=0` for x264 and x265, `irefresh-type=2` for SVT-AV1).
  A 10-bit source exports 10-bit (I010) in HEVC and AV1 and 8-bit in
  H.264, or 8-bit when the job asks. BT.709 limited range with left
  chroma siting, tagged.
- **The MP4** (updates D4). FFmpeg's mov muxer writes the temporary
  file with `+negative_cts_offsets`, so the video's composition times
  need no edit, and the movie timescale is the audio's rate (48 kHz, or
  a copy's own) so that an audio edit can end on a sample (item 7).
  Then one last pass of our own (`inject::rewrite_into` with `Finish`)
  writes the finished file beside it: `st3d` (mono) and `sv3d` (the
  whole sphere, equirect, pose 0) on the video entry and `SA3D` on
  ambiX audio for a 360 export; the Spherical Video V1 `uuid` beside
  V2 (item 8); the video's one identity edit removed, so its first
  frame is at 0 with no edit list; and the moov first with every chunk
  offset moved with its data, as faststart would. The pass reports its
  bytes as progress and stops on cancel. The muxer's file is removed
  once the finished one is whole.
- **Audio** (section 8.5): the clip's first audio stream, or its ambiX
  one. **Copy** takes AAC from the packet before the trim's first
  sample (AAC's windows overlap by a packet), stamped from the trim's
  start so the first come before 0, and the muxer's `elst` skips to the
  first sample exactly; the last packet's duration is cut to end on the
  trim's end, where the muxer's edit then ends. So no `elst` patch is
  needed, unlike the plan's: the end is exact on 6.1 too. PCM is cut at
  the exact samples with no edit. Anything else (Opus, a stream whose
  ticks aren't its samples, ambiX in a flat export) is encoded again
  with a warning. PCM ambiX can't be copied into a 360 MP4, as YouTube
  takes PCM spatial audio only in a MOV: the export refuses Copy with
  that reason and asks for AAC, and the export window will offer AAC
  for such a source (item 27, M2.6). **AAC** decodes at 48 kHz
  and encodes at 256 kb/s stereo, or 384 kb/s for four channels of
  ambiX labelled `4.0` without intensity stereo or noise substitution
  (D17). A flat export hears ambiX as media's stereo decode does.
  **None** writes no track.
- **The output** (D16 as updated in M2.4): the temporary files hold a
  lock and the next export sweeps a killed one's. Before it starts, the
  export refuses (`NoSpace`, with both numbers) a folder with less free
  space (`statvfs`) than two copies of the estimate, since the muxer's
  file and the finished one are both on the disk until the first is
  removed (item 28). The estimate (`EncoderSetup::estimate`) is the
  video at `maxrate` and one `bufsize` beyond it, a tenth more for the
  container, and the audio. The plan counted `maxrate` × the duration
  × 1.1 alone, but an encoder may start with its VBV buffer full and
  spend it, so a short export could pass that by up to two seconds of
  the cap. A filesystem without `statvfs` gets a warning.
- **Checks before the file is put in place** (section 9, item 53): the
  finished temporary file is read back through media's probe, and the
  export fails, leaving nothing, unless it is whole, its moov comes
  before its media data, it has one video stream of the codec, size,
  frame count, duration (within a frame) and rate asked for, the audio
  planned (none, or the codec, rate and channels), and for 360 `st3d`
  mono, `sv3d` of the whole sphere at pose 0, the V1 box (spherical,
  stitched, equirectangular) and `SA3D` first-order ambiX on ambiX
  audio; a flat export must have no spherical metadata. The `Report`
  lists each check with what it found.

  *Updated 2026-11-11 (review-fix slice):* the checks above are our own
  parser's reading (D4), so a box FFmpeg reads otherwise passed them
  (F123). Three more checks follow, of what FFmpeg's own demuxer reads
  of the header (`probe::demuxer_view`, `check::check_demuxer_view`):
  `ffmpeg_sphere` (the one video stream's spherical side data is the
  whole sphere, equirect, mono, at no pose for 360, and absent for
  flat), `ffmpeg_ambix` for ambiX audio (the audio stream's layout is
  "ambisonic 1") and `ffmpeg_log` (no line of FFmpeg's log complains of
  a spherical box, `probe::SPHERICAL_COMPLAINTS`; such a line is listed
  however long the log is). A complaint fails the export for now: one
  constant, `SPHERICAL_COMPLAINT_FAILS`, would make it a warning, which
  is Pat's call. `sa3d` also wants what FFmpeg 6.1's reader takes
  (F124): version 0, no head-locked stereo, and the identity channel map
  (`0..channels`); the 360 export test's copies with `SA3D` of version 1
  or a reordered map fail it.
- **Parity floors** (item 31, section 11): an export decoded again is
  held to `StillRenderer` of the same views of the same source frame in
  the encoder's planes, every frame, by luma PSNR and SSIM. Each floor
  is the worst frame measured on lavapipe with FFmpeg 6.1 (libx264
  0.164.3108, libx265 3.5, SVT-AV1 1.7.0) less 3 dB and 0.003:

  | Export | Worst measured | Floor |
  |---|---|---|
  | flat 16:9 1080, libx264, 8-bit, 60 frames | 52.27 dB, 0.99811 | 49.0 dB, 0.995 |
  | 360 3840, libx265, 10-bit, 15 frames | 58.83 dB, 0.99961 | 55.5 dB, 0.996 |
  | flat 1:1 1080, libsvtav1, 8-bit, 15 frames | 50.06 dB, 0.99754 | 47.0 dB, 0.9945 |
  | flat 1:1 1080, libsvtav1, 10-bit, 15 frames | 51.49 dB, 0.99888 | 48.5 dB, 0.9958 |
  | flat 16:9 1080 `--draft` (960 × 544), libx264, 8-bit, 15 frames | 51.33 dB, 0.99723 | 48.0 dB, 0.994 |

  The draft's row (M2.9) holds the whole picture at the draft's size:
  until then a draft rendered the preset's full size and encoded its top
  left quarter, and a picture of another size than the stream's is now
  refused (`StridedPlanes.size`). The views follow the moving marker and the frame counter, so both
  controls fall far below every floor: the view turned 1° (best about
  20 dB) and the frames shifted by one (best about 24 dB).
- **The image metrics** (PSNR, SSIM, difference statistics) move from
  testkit to `spherecut_render::compare`, so that agent can measure an
  export (A2, item 32). render gains no dependency (D28).

**M2.5** (section 8.2 and 8.3, amendment 2 items 25, 47, 49 and 52):

- **VA-API encoders** (`h264_vaapi`, `hevc_vaapi`, `av1_vaapi`) on the
  render node of the GPU that renders, the same node the decode uses
  (D30). VBR at the preset's bitrate with the same `maxrate` (1.5×) and
  `bufsize` (2 s of it) as the software encoders, a keyframe every
  second in closed GOPs (`+cgop`, every GOP from an IDR frame), and no
  QP, which VBR doesn't read and av1_vaapi would take on a 0 to 255
  scale (item 49). The YUV pass writes NV12, or P010 for 10-bit HEVC
  and AV1, and media uploads each frame to a surface of the encoder's
  frame pool; H.264 stays 8-bit, as the drivers encode it.
- **Mesa's quality level** is FFmpeg's `compression_level`, read as bits
  (research note encode.md): 1 says the rest is set, bits 1 and 2 the
  preset (speed, balanced, quality, high quality), bit 3 pre-encode and
  bit 4 VBAQ. High is quality with pre-encode and VBAQ (29), Medium and
  Small balanced (3), a draft speed (1). `bench_export_vaapi_levels`
  measured each on odin (RX 7600, 2026-10-31; 4K from the 5.7K clip,
  one run each, fps / worst luma dB / Mb/s for speed, balanced and 29):
  H.264 35.3 / 45.20 / 36.6, 37.5 / 44.71 / 28.5, 25.9 / 45.20 / 36.2;
  HEVC 38.2 / 47.16 / 28.9, 39.2 / 46.44 / 25.7, 36.9 / 47.16 / 27.4;
  AV1 38.5 / 43.02 / 15.0, 39.7 / 43.55 / 20.6, 25.5 / 43.03 / 15.7.
  VBAQ moves luma PSNR by half a dB either way, as it should (it spends
  bits where the eye sees them, not where PSNR counts), and in a whole
  export the encode isn't the slow stage (below), so the table stands.
- **The order and fallback** (section 8.3). `auto` tries the codec's
  VA-API encoder where there is a render node and this FFmpeg has it,
  then the software one; with no node or no such encoder it goes
  straight to software and says why in `fallback` (`hw_unavailable`).
  A VA-API encoder that fails to open, or on a frame within its first
  second, restarts the export in software from frame 0 with the reason
  (`hw_unsupported` or `hw_failed`); past the first second a failure
  fails the export. `vaapi` alone fails instead (`no_encoder`, or the
  hardware's code: exit 3 in the CLI). H.264 wider than 4096 is past
  VCN 4's limit: it goes to libx264 at level 6, with the warning
  `h264_level_6`.
- **AV1 only at a size VA-API needn't pad** (odin, 2026-10-31). VCN 4
  pads AV1 to a multiple of 64 × 16 (1080 lines to 1082, a mode of its
  own), and the file decodes at the padded size: odin's 1080 × 1080
  parity export came back 1088 × 1082, and decoders don't crop to the
  render size (dav1d and FFmpeg's own decoder turn it into an aspect
  ratio; Chromium's WebCodecs ignore it). H.264 and HEVC crop theirs in
  the stream (frame cropping, the conformance window), so they are
  untouched. AV1 goes to av1_vaapi only where the size encoded (the
  draft's, for a draft) is a multiple of 64 wide and 16 high: 2560 ×
  1440 and 3840 × 2160 flat, every 360 preset, and most drafts. At any
  other `auto` goes straight to libsvtav1, its fallback `hw_unsupported`
  ("av1_vaapi would pad 1920x1080: ..."), and `vaapi` alone fails with
  that code (exit 3). The rule holds for every driver until a Tier 2 run
  shows one decoding at the size asked for; reports say VCN 5 doesn't
  pad.
- **The decode path** (item 25): `auto` decodes on VA-API on the same
  node, going on in software if it can't (D3's fallback, through the
  backend's `Fallback::Software`), and the report's `decode` says where
  the last frame was decoded and the first fallback; `software` decodes
  on the CPU. With no node, `auto` is software, with the reason.
- **60 fps** (item 47): the bitrate's rate factor is the rate over 30
  up to 30 fps, and above it (rate + 30) / 60, so 60 fps is 1.5× the
  30 fps bitrate, not 2×: half again for twice the frames, as the
  encoders' own rate tables have it.
- **`--draft`**: half the preset's size each side (rounded up to a
  multiple of 8), rendered at that size (`render::frame_views_at`), the
  encoder's fastest setting (`ultrafast`, SVT-AV1's 12, Mesa's speed),
  and the bitrates scaled by the pixels.
- **Codes on every warning** (D27's list), and a write the disk refuses
  is `io_error`, the file's, never the encoder's (D51).
- **Stage times.** The report's `stages` give each stage's busy time
  over the try that made the file: decode, render (the upload and the
  draw), readback (copying the planes back, timed after the GPU has
  drawn them), encode (with the mux, and the video's flush at the end,
  so a VA-API failure there on a file shorter than a GOP still hands
  over to the next encoder), and the last pass (the audio's flush, the
  MP4 pass and the checks). They name the slow stage when an export
  misses real time.
- **Tier 2** (`crates/export/tests/tier2_export.rs`, `cargo xtask
  hw-test`): every format doctor finds working on VA-API against its
  software twin and the parity reference on the same GPU, each decoding
  at the output's size; an 8K 360 export through VA-API that A1's
  `check` passes for `youtube_360`; the 4K30 bench (a 3840×2160 reframe
  of the 5.7K perf clip and of an X5 `.lrv` proxy, H.264 at High, and
  HEVC and a draft as well, gated at 30 fps); and the quality levels'
  table.
- **odin's run** (RX 7600, Mesa's radeonsi, FFmpeg 8.1, at 6993987,
  2026-10-31, `hw-reports/odin-6993987-m25.md`). The 4K30 gate passes:
  H.264 at High 32.5 fps (31.7 to 34.2 over 3 runs), HEVC 44.4, a draft
  54.9, from the `.lrv` proxy 46.8. Decode is the slow stage (29.9 ms a
  frame of the 5.7K clip in H.264's run, 22.1 in HEVC's), then render
  (9.7), encode (6.6) and readback (3.0): the stages overlap, so the
  rate is about the decode's. Parity, worst luma PSNR and SSIM through
  VA-API (software in brackets): H.264 50.78 dB, 0.99729 (52.32,
  0.99817); HEVC Main 53.15, 0.99808 (53.07, 0.99834); HEVC Main 10
  54.30, 0.99914 (58.95, 0.99962). Their floors are those less 3 dB and
  0.003: 47.7 and 0.994, 50.1 and 0.995, 51.3 and 0.996. AV1 was padded
  (above), so its cases moved to 2560 × 1440 and 3840 × 1920, and odin's
  rerun at 6ed8172 (`hw-reports/odin-6ed8172-m25b.md`, FFmpeg 8.1.3)
  measured them: AV1 49.95 dB, 0.99673 (51.60, 0.99778); AV1 in 10 bits
  47.28, 0.99663 (60.37, 0.99969); the square AV1 through libsvtav1
  48.92, 0.99695. Their floors are 46.9 and 0.993, 44.2 and 0.993. VCN
  4's 10-bit AV1 is 13 dB under SVT-AV1's and 2.7 under its own 8-bit
  one, still 7 dB over PLAN's 40 dB, so it stands (below). The 8K 360
  export through av1_vaapi ran at 10.0 fps, 35.3 Mb/s (decode 5.7 s of
  8.0): seen on stderr at 6993987, not in a report, since libtest drops
  a passing test's output. Since the review-fix slice the test records
  both (`bench::record`, "360 8k export <encoder>"), and odin's report
  at 0b3ab9b has them: 10.16 fps and 35.30 Mb/s
  (`hw-reports/odin-0b3ab9b4d0.md:252-253`).

Not yet, and where it goes:

- **ambiX isn't turned with the picture.** A 360 export whose output
  orientation isn't the identity turns the video but not the sound
  field, and says so in a warning. Turning first-order ambiX is a 3×3
  rotation of its X, Y and Z channels; no slice has it yet, and PROGRESS
  lists it as open.
- ~~A full disk leaving no file~~: done in M2.5, through `spherecut
  render` on a tmpfs of its own and an injected `ENOSPC` (D51).
- **Opus** (D17's revisit) stays out: it isn't copied, since how its
  pre-skip and an edit list combine is unverified, and the encode is
  AAC. D17 stands for M2.
- ~~The VA-API encoders, the order and fallback, and the 5.7K export
  bench (item 52)~~: M2.5, above.
- **10-bit AV1 on VCN 4** is 13 dB under SVT-AV1's at the same bitrate
  (odin's rerun, above), where H.264 and HEVC Main are within 2 dB of
  software's. The levels' table is 8-bit only; whether a quality level
  or a higher bitrate closes it is a Tier 2 run of its own, and until
  then the 10-bit floor is the measure less 3 dB.

Why one last pass of our own rather than the muxer's faststart and a
patch: faststart is a second pass anyway, and ours already has to write
`sv3d` and `SA3D`, which the muxer can't; doing the V1 box, the video
edit and the move in the same pass costs one copy of the file instead
of two, and keeps the result checkable by the same parser (D4).

Why the copy cuts its last packet rather than patching the `elst`: a
packet whose duration ends on the trim's end gives the muxer's own edit
that end in every FFmpeg we build against, so nothing writes into the
muxer's boxes, and our decode (which applies an edit's end itself)
reads the trim back to the sample.

*Updated 2026-11-01 (M3.1, P-DEC's K1 on odin):* the export decodes a
dual-fisheye source as a pair: two `HwOutput::Download` decoders, one
per lens track, which the M3 plan's section 12 zips by time and ends at
the shorter lens. Pairs decode on Vulkan Video download wherever doctor
says Vulkan Video decodes the format (HEVC on the X5), on VA-API
download where it doesn't (huginn as last measured), and in software
as the fallback, with the two decoders on one thread, which won on both
paths on odin. K1 measured odin's 8K30 pair (clip 9) beside a 4K30
VA-API H.264 encode at 33.2 fps a lens on Vulkan Video download (32.0
with a thread a lens) and 18.5 on VA-API download (14.2), each under
K1's 36 (30 × 1.2): above real time on Vulkan Video, without the
margin. So Redirect 2 fires and M3.11b opens: the export decodes onto
its own device through path B (Vulkan) or A (VA-API), never through
RAM. Alone, Vulkan Video's pair decodes 78 to 79 fps a lens, the pixel
rate of one lens alone at 155, so the video engine, which the encoder
shares (D56), looks like the limit rather than the copy through RAM:
M3.11b measures its decode beside the encode before anything else is
built on it. huginn's K4 (and K2's export half) are pending its paste.

*Updated 2026-11-30 by D69 (M3.11):* the pair's decode and the export's
end as built. A `dual_fisheye` source's two lens tracks decode through
two download decoders stepped in turn on the one `export-decode`
thread, on K1's path from doctor's decode checks
(`pipeline::pair_decode`): Vulkan Video download where they say Vulkan
Video decodes the lenses' format, else VA-API download where they say
VA-API does and the render node is there, else software, each hardware
path going on in software if it can't, and the report's `decode.path`
can read `vulkan`. The zip fails the export `lenses_apart` when a
pair's two frames aren't at one time, and the export ends where the
player ends the pair, at the shorter lens's end (the earlier of the
decoders' durations, never their frame counts), its trim and audio
brought back to it, with a `lens_short` warning in the viewer's words
where the counts differ. Every export's checks hold `color` (F052)
after `rate`. The decode onto the export's own device is still
M3.11b's; D69 has the rest.

## D53. The toolkit check: a timeline prototype behind a hidden flag, and its gates

*2026-10-31, M2 slice M2.2b. Updates D26. M2's plan reserved D51 and
D52 for M2.5 and M2.4, which land before this in their slices. The
result is filled in from odin's run (M2.2b) and again at M2's end
(M2.8).*

D26 checks egui against a timeline before the GUI work commits to it.
The check is `spherecut --timeline-proto` (`spherecut_app::proto`), a
hidden flag of the app's binary, on the device the viewer would take:

- **What it draws**: a seeded timeline of 500 clips (1 to 30 s, some
  gaps) on 6 tracks, each clip a rounded rect with its name from 40
  points wide and its own 160 × 90 thumbnail texture tiled along it
  from 8 points; a ruler with timecode at 80 points or more apart; a
  playhead stepping at 30 fps; snap lines (at most 4) while a clip
  moves; and an overlay with the UI's interval, work and build times
  and a sparkline.
- **What it does**: a clip moves with snapping (its start or end,
  whichever is nearer, to clip edges and the playhead within 8
  points); an edge trims with ripple (every later clip on the track
  moves by the change); the ruler scrubs; Ctrl and the wheel, or a
  pinch, zoom about the pointer between the whole timeline and 2 s on
  screen; the wheel pans.
- **The run**: with `--proto-out`, a script drives it in 12 s cycles
  (zoom sweep, drag, ripple trim, pan), injected as raw input before
  each pass, and the document (`spherecut.timeline-proto/1`,
  `docs/cli-json.md`) gives presented frames, late frames, and the
  p50/p99/max of the interval between passes, each pass's own work
  (eframe's count) and the prototype's own build time, after the first
  second; what was drawn and done; and a screenshot.
- **The gate** (`gui_proto`, Tier 2): presented ≥ 99%; work p99 under
  one refresh period; interval p99 at most 1.5 periods; every action
  landed, the zoom reached 2 s, all 500 textures loaded; no blocking
  call on the UI thread. At the desktop's scale, and at egui zooms of
  1.25 and 1.5 when that is 1.0; on odin also with GNOME at 125%.

Why:
- **A flag, not a feature-gated binary** (section 12 of the plan had
  `--features proto --bin timeline-proto`): hw-test already builds and
  runs `spherecut`, so the flag needs no second build and no feature
  that the check builds anyway; it adds no dependency.
- **Work and interval apart**: under vsync a pass's interval is the
  refresh period, so "UI p99 under the period" fails on jitter alone.
  What has to fit in a period is the pass's own work; the interval
  gate catches passes that miss presents for other reasons.
- **Scripted input as raw events**, not calls into the model: egui
  then does its own hit testing, drag tracking and zoom handling, as it
  would for a person.

Result (M2.2b, odin at a9d7028, `hw-reports/odin-a9d7028-proto.md` and
`-proto-125.md`): every run passed. On the RX 7600 at 60 Hz, at the
desktop's scale with egui zooms 1, 1.25 and 1.5, and with GNOME at
125%: presented 99.8% to 100% (at most 2 late), the interval p50 16.7
ms and p99 17.1 to 17.6 ms, each pass's work p50 0.5 to 0.6 ms and p99
1.6 to 1.7 ms (a tenth of the period), the prototype's own building
p99 0.3 ms; every move, trim, zoom (2 s to 963 s on screen) and pan
landed, with up to 248 thumbnails and 82 names drawn in a pass. egui
holds the timeline with room to spare; the check is run again at M2's
end (M2.8).

Revisit if: a run fails (D26: Pat decides before anything changes);
the reframer's real timeline (M2.6) draws far more per clip than this
does; or huginn's laptop scale differs from what was tested.

## D54. The reframer's GUI, part 1: the untitled project, the keyed view, the strip and the play span

*2026-10-31, M2 slice M2.6. Updates D34 (the player plays a span).
Amendment 7 of the M2 plan lists where this differs from its section
10.*

**A project is always open with a video.** Opening an equirect video
makes an untitled project of it once its first stream opens: a job
reads the file's size and first MiB (its fingerprint, D47), and the
project is made on the UI thread from the view on screen, after any
drag or projection switch ends, so the view doesn't jump. One key on
each lane holds that view; the output is the 16:9 default. A video
shown in the raw view (lenses, a flat source) gets no project until M3
stitches it. Opening a project file loads it on a job, checks its
video (missing: the keys and trims are kept and a notice says where to
put it back; changed: it opens with a warning), then opens the video.

**The file work never waits.** Load, save and the "is a file there"
check run as jobs (`may_block` panics on the marked UI thread in every
reframer test). Save writes to the project's file, else opens Save as
in the project's folder, else the Files pane's, else the video's. A
save that would replace a file asks "Replace it?". "Save changes?"
comes before an open, a close or a quit with unsaved changes, with
Save, Don't save (Quit without saving) and Cancel; Save saves first and
then takes the step. Asked while a save already runs, the step waits for
it and, if the project changed since that save began, for a second save
of the changes too (M2.9: it used to take the step after the first, the
later edits unsaved). A save finishing for a project since let go
changes nothing (a generation count).

**The viewer shows the keyed view, framed.** For a flat output the
viewer draws the output's frame at 90% of the side it meets, centred
on whole pixels, and the lens past it at a quarter of the light
(`Framing`, D49), and the pointer maps through the frame (amendment 2
item 29). Each frame it sets the view from `ViewAnim::at` at the
presented frame's source time. A change of the view is then one of
three looks, named in the overlay's `view` line:

- *keyed*: the view is the keys';
- *editing a key*: paused, the view moved; it becomes key edits, one
  "Reframe" undo step, when a drag ends or after 400 ms of rest for a
  scroll, a key or a switch. It edits the key at the playhead (within
  half a frame) on each lane it changed, or a lane's only key, with the
  spins that keep a turn past 180° going the way it went (D50's sticky
  spin, as the curve editor's);
- *look-around*: playing, or no key to take the change on some lane.
  The badge "Not keyed: Alt+K to key" shows in the frame's corner, and
  play, a seek, a step or a scrub goes back to the keys. Pausing keeps
  it.

`Alt+K` keys the view on screen at the playhead: the key there changed
on each lane that has one, a new one on the others, one step. A 360
output keeps M1's free look and isn't keyed from the viewer (M2.7's
equirect preview and sphere overview are where it is).

**The strip** replaces the scrub bar while a project is open: markers,
the scrub bar (as wide as the lanes' time scale, so a time has one x in
both) with the in and out handles and the source past them dimmed, and
a lane of diamonds for each of orientation, FOV and
projection, with the playhead across all. A click on a key selects it
(Shift or Ctrl toggles it in the selection) and seeks to it; a drag moves the selected keys,
snapped to frames or with Shift to a marker or the playhead within 8
points; right-click sets the ease (the six presets); Delete removes the
selection, but a lane keeps its last key and a notice says so.
**Escape** during any drag (the picture, a key, a marker, a handle, and
D55's curve dots and front) lets it go unkept, the view back where it
was: egui ends a drag on Escape as it does on release, so each drag's
end looks for it. A drag whose widget goes away under it (its key
deleted or undone mid-drag) is let go of too, unkept, so nothing of it
is left to move a key later or hold an export to the UI's pace. Markers
move by drag, rename by double-click and are removed from their menu;
`M` adds one at the playhead. The handles move in and out, in staying a
frame before out. A drag draws where it goes and edits on release, one
step; an edit `apply` refuses is a notice, never a partial change. Keys
outside the trim are hollow.

**Play keeps to the trim** (D34's `PlaySpan`): play stops on the last
frame before out, or with `Ctrl+L` loops to in; play at or past out
starts at in; seeks and steps reach the whole source, and a seek past
out while playing plays on. Opening or closing a video clears the span.
`Player::close` leaves the player empty, its frames unshown.

**Keys.** egui's `consume_key` matches a key whatever extra Shift or
Alt is held, so the chords are tested first: `Ctrl+Shift+Z` (or
`Ctrl+Y`) before `Ctrl+Z`, `Ctrl+Shift+S` before `Ctrl+S`, `Alt+K`
before `K`. `I`, `O`, `M`, `Delete`, `Alt+[` and `Alt+]` are the
strip's (amendment 2 item 36 keeps `J`, `K` and `L` for M5).

**Tests** (`crates/app/tests/reframe.rs`, on lavapipe, the UI thread
marked): the trim plays to out, again from in, and loops; `Alt+K` keys,
the viewer draws the keys' view between keys, Edit ▸ Undo by its step's
name and `Ctrl+Shift+Z` redo; a change off a key settles into a
look-around with its badge and a step ends it, and playing makes any
change one; a drag on a key is one "Reframe" step that undo takes back;
a lane's only key takes a zoom anywhere; a turn past half way round
keeps its way; Escape lets a drag go unkept; the strip's click, drag,
ease menu, Delete (of the key being dragged too), marker, in handle and
its bar's time scale; save as, reopen with Don't save and with Save,
quit asking, and Save from the quit prompt while a save runs. The viewer's under-cursor tests run with a
360, a 16:9 and a 9:16 output.

Why:
- **An untitled project at once**, rather than a viewer that plays a
  file until the user makes a project: every reframing gesture is then
  an edit with undo, and saving is the only extra step.
- **Three looks** follow section 10.2: nothing is keyed by accident,
  and a key is one press away. The rest before a scroll's edit keeps a
  wheel's many events one undo step.
- **The view on screen at the project's making**, on the UI thread: a
  view taken when the job started would jump back if the user dragged
  meanwhile.

Revisit if: M5's multi-clip timeline replaces the strip; a user finds
the 400 ms rest too short or long; or M2.7's sphere overview needs the
360 output keyed from the viewer.

*Updated 2026-11-29 by D70 (M3.10):* "A video shown in the raw view
(lenses, a flat source) gets no project until M3 stitches it" now holds
for the lenses only where they aren't stitched. A camera's file whose
calibration reads and whose source `validate` takes at the default tune
makes an untitled project whose media is its dual fisheye source (the
table's geometry, `Tune::default()`, gains off), made on the making job
beside the fingerprint, so that the UI thread reads no trailer, and the
viewer shows the pair stitched through that project's rig: the keyed
view, the framing, the strip and every edit work on it as on an
equirect's. A file without a calibration, one whose source is refused,
and one of a camera the table doesn't stitch still get no project, shown
as their lenses with a notice; so does a two-lens file that names no
camera. View ▸ Raw lenses shows a stitched pair as its lenses with its
project kept, as a view setting, no edit. An agent-made project of a
camera's file stays open (M3.0, 13.1), stitched where its source is a
dual fisheye that can be stitched (otherwise its lenses with the notice
that says why, as above; D70's fix round, 2026-11-30, R40), and as its
lenses with "Stitch it" on offer where it is equirect.

## D55. The reframer's GUI, part 2: the curve editor, the sphere overview, the Inspector and targets, the export window and its pace

*2026-10-31, M2 slice M2.7. Amendment 8 of the M2 plan lists where
this differs from its sections 10.4 to 10.6 and 11.*

**The side tabs.** Info, Inspector, Doctor and Files share the upper
tab row beside the viewer; Curves and Sphere share a lower one under
it. Six tabs in one row didn't fit the side panel at the default size,
and a tab out of sight can't be clicked. A layout saved before M2.7
gets the new panes beside Info.

**A drag shows before it edits** (amendment 2 item 39). The curve
editor's dots, the Inspector's numbers and a 360 output's front change
a preview held by the doc: a copy of the clip's `ViewAnim` (or of the
output) with the one value changed, drawn by the viewer and every pane.
The project changes only when the drag or the typing lets go, through
`apply` and its checks, as one undo step named for what changed ("Move
yaw", "Set FOV", "Turn the front"). Any edit, undo or redo drops
the preview, so a preview never outlives the state it was made from.

**The curve editor** draws a row each for yaw, pitch and roll in
degrees, the FOV, and the projection (a band per segment, the morph's
progress drawn in its ease's shape), over the clip's source time, the
source past the trim dimmed. Yaw and roll are unwrapped, each
segment the shortest way plus its spin's turns, so a turn reads as yaw
rising past 180°. Where |pitch| > 85° yaw and roll are broken and
greyed and their dots don't drag (section 6.4). Dragging a dot up or
down changes that value of that key only: `with_angle` rebuilds the
key's orientation from its own yaw, pitch and roll with the one angle
changed, and section 6.4's sticky spin (`follow_spin`) keeps the
neighbouring segments turning the way they did. `Ctrl` and the wheel
zoom about the pointer, the wheel or a drag of the background pans, a
click seeks.

**The sphere overview** is an equirect thumbnail of the frame on
screen, drawn by the viewer's own projector in flat mode into a texture
of the pane's size (an equirect source is its own thumbnail), no second
decode; it redraws only when the frame or its size changes. Over it:
the view's footprint (the output frame's edge on the sphere, red), its
centre, the centre's path over the trim, each orientation key's
centre, the look-at targets with their names, and a 360 output's front.
A click turns the view to look there, level: for a flat output as a
change of the view (D54: key edits on a key or a lane's only key,
else a look-around), for a 360 output its front ("Turn the front").

**The equirect preview** (amendment 2 item 37): View ▸ Preview the 360
output shows a 360 output in the viewer as it will export, the whole
sphere turned to its front, and a drag there turns the front (one step
on release). It is greyed for a flat output.

**The Inspector** shows the view at the playhead in numbers (yaw,
pitch, roll, FOV, projection and morph), editable where a key is; the
selected keys' time, ease and spin, and what an orientation key aims at
(none, or a target: `aim` keeps its roll, and "none" turns it back into
the direction it looks in at its time); the trim's in, out and
duration (read only); the sequence's output, a 360 output's front and
the rate; and the look-at targets, each renamed, keyed where the view looks at
the playhead ("Key here": the target's key within half a frame moved,
else a new one), or removed. "Add a target where the view looks" adds a
fixed one in the clip's media, named by its number.

**The export window** (`Ctrl+E`, File ▸ Export…, greyed with no
project). Every choice is an edit to the sequence, an undo step like
the Inspector's, so the project saves what the export used: the output
(the preset rows, flat and 360) and the export settings (codec,
quality, encoder: automatic, the GPU's or software, as `render
--encoder`; audio; motion blur). The codecs are listed in the order the
doctor's export encoders give, the ones this machine can encode first,
each with the encoder it would use, "(no encoder here)" for the rest.
Audio Copy is greyed, with the reason on hover and under the choice,
when the export crate's own check (`copy_refusal`, the rule its audio
plan applies) says it can't copy; that check reads the file, so it runs
on a job per media and output. The range is the trim, or the selected
keys from the first to the end of the last key's frame. The file is a
name (the project's, `.mp4` added) in the Files pane's folder, else the
project's, else the home folder.

Start runs the export on a clone of the project with the range set as
its trim, so edits made while it runs don't reach it. Starting it looks
at the output path and the render node, so it runs on a job too
(`export-start`), and Cancel works while it starts (it then ends as
cancelled, without asking about a file there). If the file is there,
"Replace the file?" asks first, and Replace exports the project as
Start found it, not as it has been edited since. The window shows a
progress bar with frames, fps and the time left, then the muxing's
percent, with Cancel; Close leaves it running ("The export goes on"),
and the window opens again on it, from `Ctrl+E` or File ▸ Export… even
once the project is closed. One runs at a time. When it ends, a notice of its
own kind says where the file is, how many frames over how long in how
much time, with which encoder and any fallback, then the checks; a
cancel or a failure says so and leaves no file (D52). Quitting while it
runs cancels it.

**The export's pace while the UI is busy** (amendment 2 item 22,
`spherecut_export::Pace`). The app's export renders on the viewer's
device and queue. While the viewer plays, a drag runs (viewer, strip,
curves, a scrub, the front) the export is held to one frame per UI
pass: before each frame it waits for the UI's next pass, or 100 ms at
most so a window that stops drawing doesn't stop it. Otherwise it runs
as fast as it can. The submit gate (D41) keeps its work out of the
window between the UI's acquire and present; the pace keeps the work
between two presents to one export frame. The smoke document reports
how many frames waited and the longest wait.

**gui_smoke's export.** `--smoke-export <MP4>` (hidden, with `--smoke`)
exports the clip's first 2 s once the run has settled, while the run
plays on, and waits for the export to end (cancelled 60 s past the
run's seconds). The document's `result.export` holds the output, the
outcome, frames, encoder, fallback, elapsed, the pace's waits, and
`while_running`: the run's settled numbers over the time the export
ran. Tier 2's gui_smoke exports on its first run and judges that span
by the run's own gates (presented ≥ 0.90, dropped ≤ 0.1 %, UI p99 ≤
1.5 refresh periods, D40). Its second and third runs (M2.8) export the
same 2 s as an 8K 360 (`--smoke-export-preset 360-7680`) and as a 4K
flat with motion blur over a keyed 90° pan (`--smoke-export-preset
flat-16x9-2160 --smoke-export-blur`), the heaviest frames amendment 2
item 22 asks about, judged the same way; the document gives each
export's stage times, and hw-test's report shows the exports under
their runs.

**Tests** (`crates/app/tests/reframe2.rs`, lavapipe, the UI thread
marked): a curve drag moves only that key's yaw, previewed while it
drags, one step that undo takes back; a click on the overview turns the
view there; the Inspector adds a target where the view looks, in the
direction it looks; an export from the window, with the loop playing,
reaches its last frame and its notice while every UI step stays under
1 s and frames wait for the UI's passes, then Replace replaces the file
with what Start was given, Cancel leaves the old one, a Cancel while it
starts doesn't ask, and the window opens on a running export after the
project closes; the overview turns a 360 output's front and the
equirect preview draws it (the view drawn is the equirect one, 2:1).
The smoke driver's test exports while it plays. The Inspector's,
curves' and overview's helpers have unit tests in their modules.

Why:
- **A preview held apart from the project** rather than an edit per
  pointer move: undo gets one step a gesture, `apply`'s checks run once,
  and a change whose pane closes before it ends leaves nothing behind.
- **Choices as edits** rather than window state: the project file says
  what an export used, and `spherecut render` of the saved project
  gives the same file.
- **One frame a pass while the UI is busy**, rather than a lower
  thread priority or a fixed rate: the GPU queue is shared and in
  order, so only the amount of work between two presents matters, and
  the UI's own pace sets it whatever the export's frame costs.
- **The kittest bound is a hang bound** (1 s a step). lavapipe runs the
  queue in order on the CPU, so a UI step during an export waits behind
  an export frame (about 80 ms at the median, 200 to 330 ms at worst in
  the test); the refresh-interval gate is gui_smoke's export on Tier 2,
  where the GPU is real.

Revisit if: M2.8's 8K export with blur on odin still stalls presents
while held (then a smaller unit of work than a frame, or the export on
a second queue); a user wants the tabs in one row on a wide screen; M5's
render queue takes the export out of the window; or a user wants the
quit to ask about a running export.

*Updated 2026-11-29 by D70 (M3.10):* the sphere overview of a camera's
pair shown stitched is the pair stitched, through the same rig packed
once a pass for the viewer, at `ViewParams::equirect` of the identity,
so the thumbnail's directions are the rig's. It is never narrower than
160 physical pixels (`overview::STITCHED_MIN_PX`, amendment 5: coarser
than about 2.5° a pixel leaves a gap at the seam that no lens covers),
drawn 1:1, a narrower pane clipping it. Over it egui's painter shades
the band where both lenses weigh and rings each lens's axis, from the
rig (`rig_marks`, made again when `rig_rev` changes), where the M3 plan
(13.2) drew the weights' debug mode into the thumbnail. A file shown as
its lenses still has no thumbnail. The Stitch tab joins Curves and
Sphere in the lower row; a layout saved before it gets it beside them.

## D56. The app's export and the window: no wait through wgpu, a smaller unit, a device of its own, the viewer first

*2026-10-31, M2.10, from odin's M2 run at 0663e05. Updates D41 and
D55.*

What:

- **Why the window missed frames while it exported.** On odin
  `gui_smoke` presented 91 %, 85 % and 58 % of its frames under the
  1080p, 8K 360 and 4K-with-blur exports (gate 90 %). The submit gate
  (D41) held: no export submission landed in the UI's window. The
  stall was on the CPU, in wgpu-core 30.0.1. `Device::poll` holds the
  device's `snatchable_lock` to read through `maintain`'s wait, and a
  surface's present takes it to write (`present.rs`), as do
  `Texture::destroy` and `Buffer::destroy`. parking_lot's lock is fair,
  so once the present waits, readers wait too. So the export's wait for
  a frame held the window's present until the GPU finished the frame.
  `Queue::write_texture` holds the same lock while it makes a staging
  buffer and copies a frame into it.
- **`Gpu::wait_for_submitted`** is the only wait for the GPU off the
  UI thread. It registers `on_submitted_work_done` and loops: a
  `PollType::Poll` (never a wait), a check for a lost device, then a
  condvar wait of at most `POLL_EVERY` (0.5 ms). The readbacks, the
  YUV read and the player's shutdown wait use it
  (`wait_for_submitted_until` for a bounded one).
- **Not a timed `PollType::Wait`.** One that times out while another
  thread triages the same device trips wgpu-core's assertion in
  `resource.rs` ("If the queue is empty, the current submission index
  ..."): the upload tests hit it with 1 ms slices.
- **The app's export uploads through the staging belt** (D36's path),
  not `write_texture`. The CLI's keeps the default.
- **A smaller unit while the pace holds** (`StillRenderer::share`,
  set from D55's pace each frame): one submission in flight, each
  after the gate; a view larger than 3840 × 2160 drawn in bands of that
  many pixels (even rows, scissored, `LoadOp::Load`); the readback in
  copies of 16 MiB. The blur keeps one submission a view. The free
  export, and the CLI, are as before.
- **Kept from frame to frame**: the YUV pass's output buffer and the
  readback's staging buffer, when the size matches (88 MB each at 8K
  in P010). A read that fails drops the staging buffer.
- **Tests** (Tier 1, lavapipe): render's
  `a_wait_for_the_gpu_holds_wgpus_lock_a_moment_at_a_time`, a second
  destroy timed while another thread waits on 32 copies of 32 MiB: 114
  ms behind wgpu's wait (the control), 0.05 ms behind
  `wait_for_submitted`. lavapipe's first destroy of a texture waits for
  the queue, so the test destroys each once first. render's
  `a_shared_render_makes_the_same_bytes`: bands and copies small enough
  to split a 192 × 96 frame give the same bytes as one pass, every
  layout and depth, with blur. The hardware measure is `gui_smoke`'s
  export runs on Tier 2.
- **odin's rerun at 5316176** (PR #20, `hw-reports/odin-5316176-pace.md`
  and `-pace-125.md`): the export tests pass, and the 8K export's
  window presented 95 % (85 % before) with its readback 3.9 s (6.0 s);
  the blur export dropped no video frame (28 before) but took 13.9 s
  (6.0 s), and its window presented 66 % with 64 late passes of up to
  100 ms, about one an export frame, while the UI's own work rose to
  14.2 ms at p95 (0.9 ms without an export). The 1080p export's window
  had one 83 ms stall, and at 125 % ran at 30 Hz throughout. The
  slowest stages in the late gaps were the viewer's decode and upload
  (63 and 77 ms in one), not the GPU's work. So the export still held
  the window up on the CPU, through something the two shared besides
  the lock above: wgpu-core's other locks (the queue's pending writes,
  which a submit holds through `vkQueueSubmit`, and the allocator's),
  or the device's single queue.
- **So the app's export renders on a device of its own** (M2.10b,
  `Gpu::beside`): a second wgpu device on the window's adapter, opened
  by the export's starting thread, sharing no lock, queue or submit
  gate with the window's, only the GPU, which the kernel's scheduler
  shares between the two a job at a time. The pace (one frame a UI
  pass) and the shared renderer's bands stay, so that the export's jobs
  stay short and few between two of the window's frames. When a second
  device can't be had, the export renders on the window's, as before,
  and says so in the log. `SPHERECUT_EXPORT_DEVICE=window` asks for
  the window's, for comparing the two; the smoke document says which
  the export used (`device`: `own` or `window`). The CLI's export has
  always had its own device.
- **Tests**: app's `the_export_has_a_device_of_its_own_unless_told_the_windows`
  and `a_device_beside_the_windows_is_another_on_its_adapter`; the
  kittest of an export while the window plays checks the device it
  used.
- **odin's rerun at 3c1a727** (PR #21, `hw-reports/odin-3c1a727-pace2.md`
  and `-pace2-125.md`): the 4K export with blur is fixed (6.3 s instead
  of 13.9; 99 % presented while it ran, 0 dropped; its run fails only on
  a UI p99 of 30.8 ms at the usual scale and passes at 125 %). The two
  runs that play 5.7K while they export still drop 1 to 6 frames, and
  the gaps' slowest stages are the viewer's decodes (37 to 81 ms) and
  uploads (54 to 67 ms): the export's VA-API decode and encode share the
  GPU's video engine with the viewer's Vulkan decodes, and an 8K HEVC
  frame takes the engine about 90 ms.
- **So, while the viewer plays, the export goes after its frames**
  (M2.10c): each UI pass tells the pace whether the viewer has a lead,
  two frames ready in its slots beyond the one it shows (`LEAD_FRAMES`,
  or as many as fewer slots hold), and while it hasn't, each of the
  export's stages waits before its next frame's work (decode, render,
  encode: `Pace::yield_to_viewer`), at most 100 ms a time, so a viewer
  that never gets its lead slows the export and doesn't stop it. While
  nothing plays the export runs as before. The smoke document counts
  the waits (`yielded`, `longest_yield_ms`).
- **Tests**: export's `the_stages_wait_for_the_viewers_lead_while_held`;
  app's `the_viewer_has_its_lead_with_two_frames_ready_or_while_it_doesnt_play`.

Why:
- **The viewer's frames first, over a rate cap.** A fixed cap (one
  export frame a video frame, or a share of the time) is right on one
  GPU at one size and wrong on the next; the viewer's slots say on any
  GPU whether it is keeping up, and a stage that waits for them gives
  the engine back to the viewer at once.
- **A device of the export's own, over a second queue.** A second queue
  isn't in wgpu 30's API. The export decodes on VA-API or in software
  (D52), never through the window's device (path B is the player's), so
  a second device copies nothing across devices; it costs the device's
  opening (a fraction of a second, off the UI thread) and the export's
  own memory, which it had on the shared device too.
- **Bands over a lower resolution or rate while held**: the bytes stay
  those of the free export, which the parity tests compare.

- **odin's rerun at 5c3e3a3 (PR #22):** the lead never ran out when a
  stage looked (0 waits in all six exports), and the results were
  3c1a727's: the 5.7K runs dropped 1 to 3 frames while the export ran,
  with the viewer's decodes taking 38 to 77 ms in the gaps; the blur run
  failed only its UI p99 (29.8 ms, 33.0 at 125%). The export decoded the
  5.7K source at 37 fps beside the viewer's 30, so the video engine was
  full, and a viewer decode waited behind the export's.
- **M2.10d, turns (branch m2/share):** while the viewer plays, the
  export's decode and encode each start a frame at most once a
  `pace::SHARE` (0.5) of the viewer's frames: a 30 fps clip leaves the
  export 15 decodes a second. The UI's pass gives the clip's frame length
  (its rate, or its average rate when it varies); a stage waiting its
  turn goes at once when the viewer stops. The smoke document counts the
  frames that waited (`slowed`) and the time; gui_smoke's export line
  says so. Pat was asked the same day whether an export should slow
  down, pause, or be let off the gate while the viewer plays; this is
  the first, built while the answer comes.
- **odin's rerun at b77e65a (PR #23):** turns helped and weren't
  enough. The 1080p export of run 0 took 118 turns (6.5 s waited) and
  4.3 s instead of 1.7, and the UI's p99 while it ran fell from 65 to
  83 ms to 33.5 ms, but the run still dropped 1 frame (3 at 125%); run
  1's 8K export took 1 turn and dropped 1 frame (p99 34.7 ms, 50.2 at
  125%); the blur run failed only its p99 (29.8 ms) at the usual scale
  and passed at 125%. gui_smoke failed 3 of 5 runs at the usual scale
  and 2 of 5 at 125%. In the gaps around late passes the viewer's
  decodes took 38 to 84 ms and its uploads 36 to 68 ms: a share of the
  engine still leaves the viewer's decodes waiting behind the export's.
  Pat's card was withdrawn and asked again with pause recommended.
- **M2.10e, the export stands aside while the viewer plays (branch
  m2/pause):** each UI pass says whether the viewer plays, and while it
  does each of the export's stages (the decode's first seek and each
  frame, each render, each encode) starts nothing until it stops
  (`Pace::stand_aside`). The stage looks at the export's stop at each of
  the UI's passes, so Cancel still ends it at once, and a UI that hasn't
  passed for 100 ms (`AT_MOST`: a stuck UI thread) doesn't hold it, so
  the export can't be stopped by the window. A frame a stage has started
  when play begins finishes. While a drag runs the export keeps to a
  frame a UI pass and the viewer's lead as before; while nothing moves
  it runs as fast as it can. The export window's progress says "waiting
  while the viewer plays" and shows no time left. The turns of M2.10d
  are gone. The smoke run, at its seconds with an export still running,
  stops the viewer, lets the export finish, and reports up to where it
  stopped: `played_s`, the gates' frames and the export's
  `while_running` end there; the export's part counts the frames that
  stood aside (`aside`, `aside_ms`) and how long it ran after
  (`after_playing_s`). Tests: export's
  `while_the_viewer_plays_the_stages_stand_aside_until_it_stops` and
  `a_stage_goes_when_the_export_stops_or_the_ui_stops_passing`; app's
  export kittest plays 20 steps, stops, and the export ends.
- **odin's rerun at a177ea9 (PR #24):** the pause holds: while the
  viewer played, every export run presented 100 % with a UI p99 of 17.0
  to 17.9 ms, each export stood aside once (about 19 s; 9 s for the
  blur run) and ran 1.3 to 6.3 s after the viewer stopped, and the blur
  run passed at both scales. The two 5.7K runs still dropped exactly one
  frame each, at both scales. Their smoke documents put it at the
  export's start: the one slow pass in the gated time comes at 1.16 s,
  0.15 s after the export started, with the viewer's upload taking 58 to
  64 ms (its slowest of the run) and a decode 32 to 37 ms. The export
  had opened its device, its decoder and the clip's first frame before
  any stage stood aside. The other late passes listed came after the
  viewer stopped, the window drawing at 10 Hz while the export ran
  (the app asks for a pass a tenth of a second while nothing plays).
- **So nothing of the export starts while the viewer plays** (M2.10e
  too): the export's starting job stands aside before it opens the
  export's device, and the export stands aside again before it opens the
  decoder and before each try opens an encoder; Cancel while it waits
  ends it without starting. The window says "Starting once the viewer
  stops". A file already at the output is found once the export starts,
  so "Replace it?" comes after the viewer stops. The smoke run's late
  passes are listed up to where the viewer stopped, as its other
  numbers are.
- **odin's rerun at 5b907e3 (PR #25): item 22 passes.** gui_smoke and
  gui_proto passed at the usual scale and at 125 %: every export run
  presented 100 % of the UI's frames while the viewer played, with a UI
  p99 of 17.0 to 17.4 ms and no frame dropped (569 of 569 in both 5.7K
  runs); the 1.16 s stall is gone. Each export ran after the viewer
  stopped: 1.4 s for the 1080p, 6.3 to 6.5 s for the 8K, 5.4 to 5.5 s for
  the 4K with blur.
- **Pat's choice (2026-10-31):** asked how an export should behave while
  5.7K plays (pause, keep the slow-down, or let exports off the
  smoothness gate), Pat chose to pause it. M2.10e is that answer; the
  turns of M2.10d (branch `m2/share`) aren't merged.

Revisit if: someone wants exports to go on while they play (then the
turns on branch m2/share at b77e65a are the start, with what odin found
of them in PR #23); a GPU drops frames with the export paused (then it
is something the export holds while it waits, its device or its
memory); wgpu-core stops holding the lock
through `maintain`'s wait, or fixes the timed wait's race, which would
let a plain wait back; wgpu gains a second queue.

*Updated 2026-11-30 by D69 (M3.11):* for a locked pair the viewer's
lead ("two frames ready in its slots beyond the one it shows", above)
is counted in pairs: the clip times after the shown pair at which both
lenses hold a Ready slot (`playback::lock::pairs_ahead`), against each
lens's share of the slots (`pair_lead`), so that one lens running ahead
while the other lags is no lead. It binds only where the lead is read
at all: while the viewer plays, once the UI hasn't passed for
`AT_MOST`, since `stand_aside` holds every stage before that, and the
lead is always there while the viewer doesn't play. The app's
`the_export_yields_while_a_locked_pairs_lens_lags` holds it, with
`Controls.per_slot_lead`, the count in Ready slots of any stream, as
its control. And "The export decodes on VA-API or in software (D52)"
is no longer all of it: a camera's pair decodes on K1's path, Vulkan
Video download where doctor says it decodes the lenses' format, else
VA-API download, else software (D52's notes); none goes through the
window's device, since each download brings the frames to RAM as
VA-API's did.

*Updated 2026-12-01 by D70 (M3.13):* Estimate distance, the Stitch
pane's second job that decodes (D70's note of this date), stands aside
as the export does while it decodes: `Pace::stand_aside` runs before
it opens its decoders and before each frame, so it decodes nothing more
while the viewer plays, the frame in flight finishes, Cancel still ends
it there, and the pane says "Waiting while the viewer plays". Its fit,
which follows the decode (`sector_q`), doesn't stand aside: play pressed
while it fits shows that line while the fit runs on, and its answer is
taken as it lands; Cancel then ends it before the fit's next frame, or
once the solve in hand returns, since a solve can't be stopped. It
stands aside on a second `Pace` of its own, `AppState::estimate_pace`,
which the UI passes each pass beside the export's, with the viewer's
wish to play and neither held nor led, so that the export's counts and
tests stay the export's (`crates/app/tests/estimate_pace.rs`). The exposure analysis
that would stand aside the same way is M3.15's.

*Updated 2026-12-02 (M3.13's fix round):* which test holds which of the
estimate's stand-asides. `crates/app/tests/estimate_pace.rs` plays
before it presses, so it holds the one before track 0's decoder opens,
in the window, beside the export's pace. `crates/app/tests/fine_tune.rs`'s
`estimate_stands_aside_once_play_starts_mid_decode` runs the worker
with no window on a `Pace` of its own and starts play while it decodes:
once on track 0's frames and once on track 1's, it decodes no more than
the frame in hand over 20 passes 10 ms apart, and goes on once paused;
with the passes 150 ms apart, past `AT_MOST`, it decodes on, as the
control must. The one before track 1's decoder opens, between the two,
is held by no test: nothing outside the worker can start play at that
moment. M3.15's analysis is to start play mid-run the same way.

*Updated 2026-12-03 by D72 (M3.15):* the exposure analysis is a job on
a pace of its own, `AppState::exposure_pace`, under this entry's rule:
`Pace::stand_aside` before the master's probe, before each decoder's
open, and before each frame under Rule A (30 fps or less) or each
target under Rule B (above it). The stand-aside before the second
decoder's open, which the note above found held by no test for the
estimate, is held for the analysis: export's
`analysis_stands_aside_once_play_starts_mid_decode`
(`crates/export/tests/analysis_pace.rs`) reaches each stand-aside
through the driver's hook, `Request.at`, and has `AnalysisFault`'s
`no_aside_before_open` and `aside_per_target` as its controls. In the
window, `analysis_stands_aside_while_playing`
(`crates/app/tests/exposure_pace.rs`) holds the driver's first
stand-aside alone: its analysis is pressed while the viewer already
plays, so 20 played passes decode no analysis frame; every later
stand-aside, where play starts mid-decode, is the export test's.
In M3.15's fix round the line's "Waiting while the viewer plays" is
said to read the viewer's state, not the pace's: it shows while the
viewer is set to play and an analysis runs, and the analysis's count,
which stands still while the job stands aside, is what holds the
stand-aside (`exposure_pace`'s control under
`Controls::exposure_unpaced` decodes while the line still says it
waits, and fails on the count alone).

## D57. Projects for agents: the folder handle, the lock, the history file, and the project tools

*2026-10-31, A2 slices A2.1 (core), A2.2 (the tools) and A2.3 (the
window's share). The A2 plan, `docs/design/a2-plan.md` sections 3, 4
and 6, has the detail; this is what was built and why.*

**One folder handle for every project read and write.** A
`ProjectFolder` is an `O_PATH | O_DIRECTORY` descriptor for the
project's folder and that folder's path. An agent gets it from its
roots (`Roots::project_folder`: beneath a read root or the write root
to read, beneath the write root to write, by `openat2` as D45's
outputs are); the GUI opens the folder by its path. Files in it are
opened with `openat(O_NOFOLLOW)`, so the project, its history and its
lock are what is in that folder, and a link at the project's name is
refused rather than replaced. The folder is the one the kernel finds,
for the GUI, the CLI and agents alike (since M3.9: F031 and the M3.9
review's R1), and media paths are made relative to, and read against,
it (D47), so all three read a project's `../clips/a.mp4` as the same
file. A media path is named as near that folder as the real paths of
its folders let it be before it is made relative: by the GUI's saves
(R8), and by an agent's tools, beneath the root, when they add one.

**The lock**, `.<name>.lock` beside the project: `flock` on a file
that is never removed or replaced, with one line saying who holds it
(`{"by": "gui" | "mcp", "pid"}`). The GUI holds it while a project is
open; an agent's `edit`, `undo` or `project` create holds it for one
call and waits up to `LOCK_WAIT` (2 s) for another call, never for the
window. Reading takes no lock, since a project file is always whole
(D16). A file that isn't a project is never locked: `edit` loads first
and locks after, so pointing it at the wrong file leaves nothing
beside it.

**The history file**, `.<name>.history`, written with the project
(both to temporary files, then the project renamed, then the history)
and stamped with the project's revision and the FNV-1a 64 of its
bytes. A history that doesn't match is stale: nothing in it is trusted,
undo is refused, and the next edit starts a fresh history and says so
(`history_reset`). No history file is an empty history. At most 16 MiB,
oldest steps first.

**Changed on disk.** A save compares what is at the name now (device,
inode, size, mtime and the hash) with what was loaded, and refuses
(`changed_on_disk`) when they differ. The lock keeps Spherecut's
writers apart; this catches the others.

**What may be replaced.** A1 never replaces a file. A2 replaces exactly
a project file that loads as a project, beneath the write root, and
its history; `project` create refuses anything already there
(`output_exists`).

**The window's share** (A2.3). Opening a project file takes its lock
first, waiting up to 2 s (`reframe::AGENT_WAIT`) for an agent's call,
so the file is read after that call's save; another window's lock is
refused at once ("open in another Spherecut window"). Then the project
and its history load on the same worker, and the window's Ctrl+Z goes
through an agent's steps, which the Edit menu names with the agent:
"Undo Set trim (claude-code)". Every save writes the history beside
the project, under the lock the window holds (the `Doc` keeps it in an
`Arc` a save job shares, so a save still running after Close holds it
until it ends), and only over the file as it was loaded or last saved:
a file changed on disk is not saved over, and the notice points to
Save As, which takes the new file's lock and lets the old one go. A
stale or unreadable history opens as a fresh one with a notice saying
which. A folder the window can't write opens its project without a
lock, saying it can't be saved there.

**The tools.**

- **Three, not four**: `project` (read a summary or one part, or
  `create`), `edit`, and `undo` with `redo: true`. One tool for undo and
  redo keeps `tools/list` within PLAN's 12 KiB; each tool has a byte
  budget (`tools::BUDGETS`: 1,000, 950, 650) that a test holds in both
  title forms. With writing on the list is 8 tools; without, `edit` and
  `undo` aren't listed (6), since every call would be refused, and
  `project` still reads.
- **Annotations**: `look` and `project` write only new files
  (`destructiveHint` false, `idempotentHint` true); `edit` and `undo`
  replace a project (`destructiveHint` true, `idempotentHint` false).
- **Edits are the project file's own `Edit` values**, so there is one
  vocabulary for the file, the GUI's history and the agent. Two
  allowances: times may be A1's forms (`"12.5"`, `"45f"`, `[n, d]`) as
  well as the file's `{"exact"}`, turned by a pass over every field
  named `at`, `start` or `end`, with frames at that time's own axis (a
  clip's media for keys, markers and trim, a target's media for its
  path, the sequence for `add_clip`'s `at`); and `add_media` takes only
  a path, probed beneath the roots, since `apply` does no I/O. A test
  walks one example of every op and checks that those field names and
  the times are the same set, so a new field can't slip past the pass.
- **The edit reference is data, not schema**: `reference.rs` holds
  every op with what it does and an example, in `Edit`'s order (a test
  fails when `Edit` gains a variant it lacks), and `project`'s `edits`
  part serves it. The examples name the ids of one fixture project, and
  the tool tests apply every one through `edit` and take it back
  through `undo`.
- **The agent's undo rule**: an agent may undo or redo a step only
  when it is an agent's step and the history is not stale (it was
  written with the project at the revision and bytes the file has).
  A user's step is `not_top`. Comparing the project's revision with the
  step's own would refuse an agent's second undo in a row, since every
  undo is a new revision.
- **`if_revision`** on `edit` and `undo` refuses (`stale_revision`)
  unless the project is still at the revision the agent decided on;
  `dry_run` checks everything and saves nothing.
- **A relative `file`** follows A1's rule (read under the first read
  root, made under the write root), so the summary gives the project's
  `file` path to go on with rather than the tools guessing which root
  was meant.
- **Paging**: a view part lists at most `VIEW_KEYS` keys a track and
  `VIEW_CHARS` characters, and lists nothing at or past `next_from`
  (the exact time as text, which `from` takes back), so the next page
  misses nothing and repeats nothing; markers and targets page the same
  way.
- **Untrusted text stays in fields.** A history's step label and a
  history file's parse error are the file's text, so a refusal's
  message doesn't quote them; the label is in the result's fields and
  the history part.

**Considered and not done.** A save tool or an open session (each call
names its file and keeps nothing, so a crash between calls loses
nothing); a lock taken for reads (a whole-file save makes it needless);
a relative project path read under the write root (a second rule for
one tool, against A1's); the whole `Media` object from an agent (it
would claim a file's size and hash without the file being read).

Revisit if: A3's attach lets an agent edit a project the window has
open (then the lock's holder changes, and `not_top` may become
"ask the window"); M3's second clip makes `add_clip` and `remove_clip`
apply; a client's limit makes the 12 KiB list too large; or a user
wants an agent to undo the user's steps.

*Updated 2026-11-13 (M3.9, D68):* projects of a camera's file. `Edit`
has 24 ops, and the edit reference has an example of each new one
against the fixture project, which gains a camera's media, 12 (the
plan's 11, an id the target's key already holds), when D57's test
passes one: the test writes a synthetic `.insv` into its folder and
makes the entry as `create` does, so that `set_source`'s camera form,
`set_stitch` (a tune and gains) and `set_caps` (a nadir fill) apply to
it and undo exactly; other callers pass none. `create` of a camera's
file, and `add_media`, make its dual-fisheye source on the server with
media's `camera_source`, or warn `no_calibration` and keep it an
equirect. `set_source` takes `{"kind": "equirect"}`; the camera form
`{"kind": "camera", "binding": …}`, which the server makes whole by
reading the media's file beneath the roots, as it probes `add_media`'s
path (the binding the one given, its status `user`); or a whole
`dual_fisheye` source, copied unchanged from the project file by a
client that can read it, whose calibration must be the one the file
holds (`calibration_mismatch` names the parts that differ). An agent
never makes a calibration: the server reads it from the file, or
checks the one sent against it, so this entry's rule holds. `wired()`,
which reads no file, skips the camera form as it skips `add_media`.
The summary gives each media's source (the camera without its serial,
the calibration's hash, the geometry with `superseded`, the tune, the
gains' mode, the profile), never the raw strings. From the review:
every tool result has `warnings`, `[]` when nothing warned, set once
in `tools.rs` (F049); and one rule for text from files in errors
(F051): an error names a project's media by id ("the project's media
1"), never by the path the project recorded or by text read from a
file, and every error's message, `valid` and `next` pass the fields'
filter as a backstop, which PLAN's A1 criterion now says too. `look`,
`compare`, `check` and `render` refuse a project of a camera's pair
`not_yet` until M3.11 (D68). `tools/list` is 12,235 of its 12,288
bytes, `project` 986 of its 1,000 (`create.media` reads "A video."),
and no other tool's description or schema changed. From the M3.9
review (R1), an agent's project folder is the one the kernel finds, as
the GUI's and the CLI's are since F031: `Roots::project_folder` reads
the path of the descriptor `openat2` gave from `/proc/self/fd`,
refuses one no longer beneath the root (`outside_roots`) or removed
(`not_found`), and names the folder as its root was given joined with
the real path below the root's. So a project reached through a folder
link beneath a root reads its `../clip.mp4` beside the folder it is
really in, as the window and `spherecut render` do, and one an agent
makes there loads in them with its media. The root keeps the name it
was given, so a root reached through a link still names its paths as
the agent does. A folder removed meanwhile is known by its link count,
not by the " (deleted)" the kernel adds to its name. From the fix
round's review, a media an agent adds is named as the window's save
names one (R8), beneath the root: `Roots::named_near` keeps, of the
names its folders give it as the kernel finds them, the one that
shares the most of the project's folder, so a project made in `link`
(a link to `real/sub`) of `link/clip.mp4` stores `clip.mp4`, not
`../../link/clip.mp4`, and moves with its clip. From R7, `create` and
`add_media` make a camera's file a source only if `validate` takes it
at the default tune: media's `camera_source` ends with the source's
`check`, and a refusal (a frame under 95°, too narrow for the default
feather; a lens's ξ at −1 or below) keeps the media an equirect with
`not_equirect` and `no_calibration`, whose parentheses carry
`validate`'s words, which name only fields and numbers. Before,
`add_media` refused such a file `bad_argument` and `create` refused to
make the project at all. `trailer_source` is the same source
unchecked, which a whole `dual_fisheye` source in a `set_source` is
compared with, so one with a tune that fits can still make such a file
a source; but no tool gives a calibration whole, so only a client that
reads the camera file's trailer itself can send one, and the camera
form on such a file is refused `bad_edit` with `validate`'s words and
a `next` to keep the media equirect. From R6, a whole source's lens
`tracks` and its camera's model and firmware must be the file's too,
refused `calibration_mismatch` at `edits[i].source.tracks` or
`.camera` before core's rule on the first track is reached: a swapped
pair or another stream would stitch the wrong pictures once M3.11
renders, and the table's geometry is looked up by the camera the file
names. The front track, geometry, tune, gains and profile stay the
client's to change. From R5, each refusal's `next` names a way that
works: the camera form, or the part exactly as the project file holds
it; and for a file that holds no calibration a stitch reads, keeping
it equirect or probing the file. No tool gives a calibration whole, so
only a client that can read the project file sends one.

*Updated 2026-11-30 by D69 (M3.11):* `look`, `compare`, `check` and
`render` render a project whose clip's media is a camera's
`dual_fisheye` pair stitched by its stored source, as the window does;
`check`'s `advice` holds `provisional_geometry` while the stored
geometry is provisional, with the table's evidence when the table has
superseded it. What they refuse is what the export refuses, in its
words (`spherecut_export::source`) with the media named by id: an
equirect source of a camera's pair, a camera the table won't stitch
and a camera's pair whose lenses the frame lock refuses (by the field,
read from the lenses' decoders before any frame or job: the M3.11
review's R1) are `not_equirect` (the refused camera's `next` "look at
the project's media file to see its lenses", and the pair that doesn't
lock's the file's `raw` view, since `look` of the file itself stitches
it), and a GoPro EAC pair stays `not_yet` until M3.18, its `next` the
file's `raw` view. `project create` and `add_media` warn
`not_equirect` of a file every render then refuses, whether or not the
file is tagged, and say "renders it ... all the same" only of one
nothing refuses (the M3.11 review's R5). No tool's description or
schema changed.

*Updated 2026-12-02 by D73 (M3.16):* `edit` takes one op that is no
core `Edit`: `apply_profile {media, path}`, the server's third expanded
form after `add_media`'s path and `set_source`'s camera form, and the
first with no `Edit` variant of its own. The server checks the media,
opens the stitch profile beneath the roots by its path, as `add_media`
takes a path probed beneath them, and records the one `Edit` it stands
for (`set_stitch`, or `set_source` for a profile with a geometry) with
the profile named as its provenance, labelled "Apply profile" when it
is the call's only op. The edit reference lists `Edit`'s ops in
`Edit`'s order and then the server's own, `reference::SERVER_OPS`, so
"in `Edit`'s order" above now reads `Edit::OPS` then `SERVER_OPS`, and
the reference test holds that order: `apply_profile` comes last, after
`set_caps`, its example naming media 12 and `profiles/indoor.json`,
which the tool tests write beside the fixture project, apply and take
back as every op's. D73 has its refusals (`bad_profile` new, last in
`codes::ALL`) and the `other_calibration` warning.

## D58. Render jobs: the job table, ids, the queue, cancel and the server's end, the output beneath the write root

*2026-10-31, A2 slice A2.4. The A2 plan, `docs/design/a2-plan.md`
section 5 and amendments 2, 5, 7, 8 and 9, has the detail; this is what
was built and why.*

**Two tools, a job between them.** An export takes minutes and a call
at most 50 s, so `render` checks everything that needs no work and
answers within a second with a job id; `job` reports on it, waits for
it (up to `JOB_WAIT`, 45 s, and never past its own call's deadline less
2 s) or cancels it. A job is in one of six states: `queued`, `running`,
`finishing` (the frames are encoded, the last pass writes and checks
the file), `done`, `failed`, `cancelled`. Once a job is done, `job`
runs A1's `check` on the file against the target its output fits
(`youtube_360` for 360, `flat_16_9` or `vertical` for a reframe) and
keeps the answer, so a second `job` doesn't read the file again.

**What `render` checks before it answers**: the project loads; each
clip's media is beneath a read root (`media_missing` otherwise) and is
the file the project recorded, by size and the hash of its first MiB
(`media_changed`); the output is an `.mp4` beneath the write root with
nothing at its name (`output_exists`); the range is inside the trim and
not empty (`out_of_range`, with the trim as `valid`); the export
prepares (its preset, frame plan and encoders, so an output size that
is no preset or a codec with no encoder fails here and not on the
worker); and the disk
holds two copies of the size estimate (`no_space`, with both numbers),
or a warning when the free space can't be read. A range is a trim of
the loaded project, never an edit of the file, and `draft` is the
export's own draft.

**The descriptors are what the job uses.** A job holds the output's
folder (`O_PATH`, from `Roots::output`) and each media file opened by
`render`, and the export reads and writes through `/proc/self/fd/N`:
the project is handed to the export with its media paths replaced by
the descriptors' (`Project::reading_media_from`, which is no edit and
no history step), and the output is `/proc/self/fd/N/<name>` with
`ExportJob::exact` set, so the export and its muxer take that path as
given and never follow a link at it (`MuxOptions::exact`). A link
planted at a queued render's name, or a folder moved under it, changes
nothing the job writes. Paths in the report and in errors are mapped
back to the ones the agent named.

**One worker, a queue of four, sixteen kept.** Renders run one at a
time on one thread (`mcp-render`, started with the first), since two
exports would share one GPU and one encoder engine and each go slower
than in turn. At most `QUEUED_RENDERS` (4) wait; a fifth is `busy`.
The output's name (the folder's device and inode, and the name) is
reserved from the moment a render is queued, so a second render to the
same file is refused when it is asked for, not when it would run. The
last `FINISHED_JOBS` (16) ended jobs are kept for `job`; older ones are
`not_found`.

**Ids** are `j<tag>-<n>`: `n` counts from 1 in this server, and the
8 hex digits of the tag are drawn when the server starts (from the pid
and the clock), so an id from an earlier server is `job_lost` (that
server's jobs ended with it) rather than another job's, and a malformed
id is `bad_argument`.

**One waiter at a time.** A `job` call that waits holds the job's
waiter; a second call that asks to wait answers at once with the state
and a note saying why, so two calls can't hold both of the server's
workers for 45 s. The waiting call sends MCP progress (frames done of
the total) as the worker updates it, and ends early when its own call
is cancelled.

**Cancel** of a queued job drops it from the queue at once. Of a
running one it tells the export to stop and waits up to `CANCEL_WAIT`
(2 s) for it to end, by when its temporary files are removed: the
answer is `cancelled` with nothing left at the output, or the state it
is still in.

**The server's end.** When the input closes, `rpc::serve` stops the
calls, then `Tools::cancel_all` (the queue
emptied, the running export told to stop, nothing more started), then
`Tools::shutdown` against the same `EXIT_GRACE` deadline, which waits
for the worker; a worker still running then is counted with the stuck
calls and left to the process's exit. An export killed outright (the
server's `SIGKILL`) leaves its locked temporary file, which the next
export's sweep in that folder removes once its lock is free and it is
older than `SWEEP_AGE`, cut from 60 s to 10 s here, since a killed
server's files are known to be dead the moment their lock is free and
an agent may render again within a minute. `spherecut mcp` installs no
signal handler (A2's review): `SIGINT` or `SIGTERM` ends it as a kill
does, and its file goes the same way.

**`spherecut call` refuses `render` and `job`**: a job outlives the one
call `call` makes, and its id would be lost with the process. The
refusal names `spherecut render PROJECT -o OUT.mp4 --json`, the same
export with its progress. Without a write root neither tool is listed,
as `edit` and `undo` aren't.

**The list.** Ten tools with writing, within the 12 KiB: `render` has
950 bytes of budget (and uses them all), `job` 650. Both are annotated
as writing only new files (`destructiveHint` false, `idempotentHint`
true), as `look` and `project` are.

**The export's part.** `spherecut_export::prepare` and `needed_bytes`
are the export's own checks made public (the preset, the plan, the
encoders; twice the size estimate) so that `render` refuses what the
export would, and `Export::start` runs the same `prepare`. Thirteen new
codes name the export's errors and render's refusals (`media_missing`,
`media_changed`, `no_space`, `job_lost`, `cannot_export`, `no_encoder`,
the three `hw_` codes, `encode_failed`, `mux_failed`,
`metadata_failed`, `check_failed`), in `docs/agents.md`'s table.

**Considered and not done.** Renders side by side (one GPU, one encode
engine: two at once is slower than two in turn); a job that outlives
its server, or a job file on disk to find it again (a server's jobs
are its own, and `job_lost` says so plainly); `render` waiting for the
file itself (minutes inside one call, against the 50 s deadline);
progress notifications sent with no call waiting (MCP sends progress on
a request); an edit of the project's trim for a range (a render
mustn't change the project it renders); cancel waiting longer than 2 s
(the export stops within a frame, and `job` again says where it got).

Revisit if: a client keeps a call open longer than 50 s, so `render`
could wait; A3's attach gives the window the jobs to show (then the
table moves to where both reach it); a machine with two GPUs makes two
renders at once worth it; or an agent needs a job found again after the
server restarts.

*Updated 2026-11-30 by D69 (M3.11, F053):* the output's folder is named
by the path the kernel opened, as `Roots::project_folder` names a
project's: `Roots::output` reads the descriptor's path, so an output
of `link/../x.mp4` with `link` pointing at `a/b` is reported, written
and checked as `a/x.mp4`, in the render's answer, the job's `output`,
its report and its check, where before they named the root's `x.mp4`
and the check read a stale file there
(`a_render_reports_the_path_the_kernel_opened`, its control the
lexical path). Nothing that worked before is refused.

*Updated 2026-12-03 by D72 (M3.15):* the job table has a second kind,
an exposure match. An `edit` whose `set_stitch` has `gains` `{"mode":
"auto"}` alone saves its "Set stitch" step and gives the job's id in
its result; the job runs on the same one worker and queue as renders (4
wait, `busy` past them, the room reserved by `Jobs::reserve` before the
edit saves, so a full queue saves nothing), and `job` reports, waits on
and cancels it as it does a render, without a `check` (`kind`
`"exposure_match"`, `samples`, `frames_decoded`; once done the
revision, the label "Exposure match" and `history_reset`; once
cancelled `"recorded": "nothing"`). A job whose code panics fails
`internal` and the worker goes on. When the server ends, a running
analysis is cancelled with the renders and the server ends within
`EXIT_GRACE`, recording nothing
(`the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing`).
`spherecut call` refuses `render` and `job` as above and now an Auto
`set_stitch` too (`bad_argument` at `edits[i].gains`), since its job
would end with the call. D72 has the rest.
In M3.15's fix round a job stale before it starts fails `stale_basis`
at once, having decoded nothing; a cancel sent while a job waits for
the project's lock after its analysis ends it within one try of that
wait (`LOCK_TRY`, 100 ms, within `LOCK_WAIT`), in 3 to 101 ms where it
took 2.0 s and ended `project_locked`; `Analysis.revision`, never read,
is gone; a job of a server that has ended says "... and the job went
with it", with `next` "render again, or send the Auto set_stitch
again"; and docs/agents.md says that `dry_run` checks the edit, not
the job queue, and starts nothing.

## D59. Compare, and projects in look and check: a sequence's frames one way, the render's times

*2026-10-31, A2 slice A2.5. The A2 plan, `docs/design/a2-plan.md`
sections 7 and 9.4, has the detail; this is what was built and why.*

**A sequence's frames, one way.** `ops::sequence` loads a project as
`render` does (its media beneath the read roots and the file it
recorded: `media_missing`, `media_changed`), gives the frames a render
makes from a time (`Frames`: frame n is at n / rate in the render and
shows the clip's media at `from` + n / rate), and renders each through
the views the export and `frame --project` use (`frame_views_at`, with
motion blur when the sequence has it) and the export's filter
(anisotropic where the GPU filters so, D49), at any size. `render`,
`look`, `compare` and `check` go through it, so the frame a tool shows
is the frame a render makes; a CLI test holds look's tile at the
output's size to `frame --project`'s PNG, sample for sample.

**Times on a project are the render's.** 0 is the render's first frame,
which shows the media at the trim's start (or at `from`), and `"12f"`
is the render's frame 12; past the render's end is `out_of_range`, with
the render's span as `valid`. Each tile gives `time`, the render's, and
`source`, the media's. So a time names the same frame in a render and
in its project, which is what comparing the two needs.

**look with a project** takes `mode` `view` (a tile a time) or `sheet`
(12 by default, from the first frame to the last), rendered at the
tile's size in 8 bits. The source's modes (`sphere`, `cube`, `raw`),
`view`, `views`, `seek: keyframe` and `assume_equirect` are refused
(`bad_argument`): the project says how a frame is rendered, and a view
of the source is a look at its media file.

**check with a project** runs D46's rules, and the target's, on the
file a render would write, without rendering: the export's `prepare`
(the preset, the encoder it would choose) and the new `planned` (the
file the last pass checks for, `Expected`, and the audio choice with
its bit rate) make a `ProbeReport` of it, with the codec, size, rate,
bit depth, BT.709 limited range, the moov first, and the metadata the
injector writes (V2 equirect mono and V1 for a sphere; SA3D for
ambiX). The rules' messages keep their words; `checked` says that "it"
is the file a render of the project would make, and the export's
warnings come with it. A flat project checked for YouTube 360 fails
`spherical_metadata`, with its fix. The check a finished `job` gives is
the proof; this is the check before.

**compare** measures PSNR and SSIM of BT.709 luma with
`render::compare` (`psnr_plane`, and `ssim_plane`, whose Gaussian is
two 1D passes so a 4K plane takes a fraction of a second), the parity
tests' code, on the scale they measure in: limited range over 255, as
an 8-bit encoder codes it, so its dB are theirs. Each time is decoded
exactly and drawn whole as coded (`Draw::Coded`) at the file's size in
16 bits a channel; a project's frame renders at the file's size in 16
bits. Luma from a file's RGB is its coded luma again, up to clamping,
so a render against its project measures the encode, as the parity
tests do in the encoder's planes.

- **Times** are the file's: `times` (up to 24), or `count` (8 by
  default) at the middles of equal parts of the shorter of the two, so
  that none is at the very end. A project's frame is the one its
  render shows at the file's frame's time, from `from` (the trim's
  start by default; a `render` of a `range` gives its `from`), so a
  render compares frame for frame.
- **Sizes**: two files must be one size (`bad_argument` with both); a
  project renders at the file's size, refused when its output's shape
  is more than 1 % off the file's (a draft's sides move by under 1 %).
- **The result** gives each time's PSNR (`"inf"` when identical) and
  SSIM, the worst of each, and the means; the mean PSNR is the mean
  error's, so one identical time doesn't make it infinite.
- **`sheet`** adds a JPEG within the inline budget: the four worst
  times by PSNR, a row each of the file, the other and their difference
  times 4 (`DIFF_GAIN`), each box-averaged down to its tile.
- **At its deadline** it answers with the times measured, `partial`,
  `measured` and `next`, once less than `COMPARE_RESERVE` (1.5 s) plus
  twice its slowest time is left; the first time is always measured.

Measured on lavapipe in a debug build: a 1 s render at flat 16:9 1080
through libx264 at the high quality, against its project, 55.18 to
55.39 dB and SSIM 0.99850 to 0.99857 at eight times, above D52's flat
floors (49 dB, 0.995); the same a frame off, 19.22 to 25.04 dB. A time
at 1080 takes about a second there. What agents are told to expect is
one rule, PLAN's least for any encoder, 40 dB and 0.98 at every time
(A2's review): VA-API and SVT-AV1 sit a few dB under the software
floors, and an 8-bit file rounds once more than the parity tests'
frames, so D52's per-encoder floors would fail sound renders; well
under 30 dB is the wrong frames.

**The listing.** compare's schema is flat (`against_file` or
`against_project`, exactly one, which the op checks) and lists in 999
of its 1,000 bytes. `project` in look and check, with `file` no longer
required (the op refuses both or neither), brings A1's five to 7,109
bytes of their 7 KiB (the plan's table rounded the share to 7,000).
Eleven tools with a write root take 12,267 bytes of the 12 KiB; seven
are listed without one, compare being read-only.

**Considered and not done.** One `against` taking either kind, told
apart by the extension (the plan flattened it to two names, so the
schema says which); luma from the decoder's Y plane rather than RGB
(the still draws RGB, and they differ only by clamping); VMAF or other
measures (D52's floors are PSNR and SSIM); a project rendered at its
own size with the file scaled to it (the file is what was delivered);
look on a project through a view of its own (a look at the media
file); check rendering a frame to be sure (`job`'s check is the proof).

Revisit if: an agent needs the source and the render side by side in
one image; a codec's clamping moves compare's numbers (then read Y);
or 1 % of shape lets a wrong project through.

## D60. M3's verification contract

*Decided in the M3 plan for M3.0 (2026-11-01; `docs/design/m3-plan.md`
section 4.1, and D60's row in its section 23); recorded by the
review-fix slice (2026-11-11), since M3.0 built it but left this entry
out.*

What: every M3 slice is checked against these rules, which its
reviewer reads before the code (m3-plan 4.1):

1. **Every check has a control that must fail**, run on every run.
   D32's rule for the goldens, "a control that stops failing fails the
   test", is `spherecut_testkit::control::must_fail(name, outcome)`,
   which every M3 suite uses: it takes a `bool` or a `Result` and
   panics, naming the control, if the doctored input passed. A control
   is a doctored input or rule, not the check's own assertion negated.
   xtask's checks keep the same rule with its own `must_fail`.
2. **Independent instruments.** synth's lens model (pixel to
   direction) shares no code with sphere's (direction to pixel), which
   the WGSL mirrors; synth composes the extrinsics with its own code
   from its own `Planted` and meets sphere's types only at a test's
   boundary. The CPU reference measures the shader, and the seam
   estimator samples through the CPU reference, never the WGSL under
   test. synth prints the calibration strings and camera parses them.
3. **Floors before gates.** A Tier 2 number on Pat's footage is
   reported with the instrument's noise floor on the same take. A row
   is recorded until its question is settled, then gated from the floor
   with at least a 3σ margin, and the switch is a reviewed change.
4. **Failing first.** A bug fix comes with a test that the slice note
   shows failing on main.
5. **Cheap Tier 1.** Each new suite has a wall-time budget and prints
   its time, the slice note records how much `cargo xtask check` grew,
   and synthetic media live in temporary folders, at most 50 MB at
   once.
6. **The push rule**: a full `cargo xtask check`, compat builds
   against FFmpeg 8.1.3 and 9.0.2, and every new or touched property
   test at `PROPTEST_CASES=100000`; from M3.6, `cargo xtask fit-matrix`
   for a slice that touches `render::seam`, `sphere::rig` or
   `synth::lens`.
7. **Provenance.** The review lists every outside source the diff used,
   and nothing comes from the Insta360 Media SDK or Studio,
   telemetry-parser's `rig.rs` or mask files, video-types' statements
   of vendor internals, the third-party stitchers the plan names, or
   DJI's stitcher constants.
8. **The slice note** in PROGRESS lists each new control and each
   measured number with its floor and machine, in place of a separate
   ledger.

Beside them: the round-trip ladder (m3-plan 4.2), one scene and one
rig climbed rung by rung from synth's points to Pat's footage, each
rung compared with the one below and with the analytic ideal; and
Tier 2c (4.4), tests that need Pat's samples and the CPU alone, which
agents run in the cloud while they build. They gate on
`spherecut_testkit::tier2::require_samples_cpu`, which needs only
`SPHERECUT_SAMPLES`; Tier 2h's gates call `require_hw_run` first,
which skips unless hw-test set `SPHERECUT_TIER2` (D9, README's
Development).

Why: conventions are M3's main risk (which lens is which, the Euler
order, a sign), and a wrong one shows only as "a bad seam". Only a
measured number with a control and a floor tells a guess from a fact.
Instruments that share code agree with each other while both are
wrong. The slice note carries the same rows as a per-PR ledger would,
with no second document to keep in step.

Considered: a ledger file per pull request (the slice note does it);
controls only for the goldens, as D32 had them (a check without one
can pass by testing nothing); Tier 2 tests that need
samples kept under hw-test alone (then the fit could only be tried on
odin).

Revisit if: a control proves flaky in a way that its check isn't, or
the ladder's thresholds stop separating a right rig from a wrong one
(M3.21's review judges them again).

*Updated 2026-12-01 (Pat's choices on the heavy tests, built in
M3.11's fix round):* rules 5 and 6 part for a few slow suites. On the
card "How should the check carry M3.6's slow new fit tests (about 130 s
against a planned 18 s)?" Pat chose "Run the heavy ones before
merges": "The fit's recovery and end-to-end tests run before every push
to main and in fit-matrix, not in every check. The everyday check
grows by about 15 s." On the card "How should the check carry M3.11's
slow export tests (about 3 minutes against a planned 15 s)?" Pat chose
the same at 01:34Z: "Rung 4's export comparisons, most of the 3
minutes, run before every push to main, as you chose for the fit.
Lighter M3.11 tests stay in every check." So xtask keeps one list, the
heavy set (`xtask/src/heavy.rs`'s `HEAVY`, a line a test binary, which
names the binary whole or its tests by name): render's `fit_recovery`
and cli's `rig_fit_e2e` whole (the fit's), export's `stitched` whole,
and the rung 4 end to end tests of the window (app's `stitch`), the
CLI and agents (`render` in each) by their names. `cargo xtask check`
leaves the set out of its Tier 1 run and says so: a whole binary by
naming every other test target of the workspace to cargo, from `cargo
metadata`, so that it isn't built or run, and a named test with
libtest's `--exact --skip`. `cargo xtask check --merge` runs everything
the check runs and then the heavy set, each line as its own cargo
command, and fails unless each test the line holds passed (a test that
fails, skips, or doesn't run because it was renamed or filtered out,
fails it, named); rule 6's "full `cargo xtask check`" is now `cargo
xtask check --merge`, before every push to main. `cargo xtask
fit-matrix` runs the fit's lines after the matrix, and `cargo xtask
heavy` the set alone. A flag of the check rather than a command of its
own, since the run before a merge is everything the check runs and
more, and one command can't leave half of it out. A heavy test is an
ordinary `#[test]`, so plain `cargo test` runs it and no Tier 2 run
(`--ignored`) lists it; `compat --test` and hw-test's own Tier 1 run
still run all of Tier 1, the heavy set with it. The check's controls
plant a scratch workspace with a failing heavy test and a failing heavy
binary: its Tier 1 run must pass it with the set left out and fail it
with either left in, and, with `--merge`, the heavy step must fail both,
naming each with its panic. On this round's 4-core box, shared with
another lane's builds and tests, in the dev profile, each binary alone:
`fit_recovery` took 107.8 s, `rig_fit_e2e` 34.9 s and `stitched`
95.9 s, and the window's, the CLI's and agents' rung 4 tests took
17.7 s, 15.4 s and 22.6 s off their binaries' runs, so the everyday
check's Tier 1 run is some 290 s shorter there; `cargo xtask heavy`
took 404 s under a heavier load. Render's `fit` binary (44 tests, 11.8
to 12.2 s quiet) is the one other fit binary over 10 s, and stays in
the check. Rule 5 still holds every other suite to its row, and the
slice note still records each heavy test's time. Each line is `cargo
test -p <package> --test <target>`, which builds against that
package's own features rather than the workspace's as the Tier 1 run
does (spherecut-media without the `fault-injection` app's, playback's
and synth's tests turn on, wgpu without dx12 and gles): every line but
app's builds its own copies of the workspace's crates, 183 files and
1.33 GB more in the target directory, and after a change to
spherecut-core they took some 67 s more to rebuild than the Tier 1
build needs, on the same box. Kept for now, since it builds each line
as a user's `cargo test -p` would; building the set inside the Tier 1
run's own build is the way to drop it, if the cost tells.

## D61. Crates for M3: camera reads the vendors' bytes, media depends on it, no stitch crate

*2026-11-01, M3 slice M3.2. The M3 plan, `docs/design/m3-plan.md`
sections 5.1, 20 and 23, has the detail; this is the layout M3.2 starts
and why. Updates D22 and D28.*

What:

- **`camera`** (`spherecut-camera`, new) reads cameras' raw files from
  their bytes, with no FFmpeg: from M3.2 the Insta360 trailer, its
  records and metadata, the calibration strings and a recording's
  companion files (`camera::insta360`), through a schema-less protobuf
  walker of its own (`camera::pb`, the M3 plan's D62). It depends on
  core and thiserror, and from M3.5 on sphere, for the types it converts
  into. Its readers take `impl Read + Seek` and each calls
  `core::blocking::may_block` first (D34), so the app reads only on its
  jobs. It has `#![forbid(unsafe_code)]`, and builds at opt-level 2 in
  dev for its properties' 100,000 cases.
- **media depends on camera, never the reverse**: probe, doctor and
  `media::project` read a trailer (M3.2's unit (c) adds the edge), so
  there is no cycle. camera's integration tests take synth as a
  dev-dependency, to hold the reader to synth's own writer
  (`synth::insv`), which shares no code with it (so those test binaries
  link FFmpeg through synth, as render's do); a unit test there would
  link a second copy of camera.
- **Lens maths and the rig in `sphere`** (M3.3); **blending, the
  instrument and the fit in `render`**. There is **no `stitch` crate**.
- **Mei's unified model** goes beyond PROMPT.md:79's
  "equidistant/equisolid plus polynomial": the X5's V3 and V6 strings
  give ξ, fx and fy.
- core's `project::file::fnv1a64` is public, so that camera, media and
  the app hash a calibration as the project does (the M3 plan's 11.1).

Why: synth's checks, the reference, the fit and the project share the
maths, and sphere already holds every projection. render holds the
reference and builds at opt-level 2. A stitch crate would hold nothing
of its own. A reader without FFmpeg takes whatever file an agent's
roots (D45) or the app's jobs opened, and needs none of D24's
confinement. The X5 writes Mei.

Revisit if: a camera's format can only be read through FFmpeg, or
camera needs a type of media's (then the type moves to core).

## D62. Our own trailer reader: a hand-written walker, D15's limits, no telemetry-parser

*2026-11-01, M3 slice M3.2, as the M3 plan decided it in M3.0
(`docs/design/m3-plan.md` sections 5.1, 5.5, 20 and 23). Updates D15.*

What:

- **camera reads the X5's trailer with its own code**
  (`camera::insta360`), from `docs/formats/insta360.md` §3 and the bytes
  of Pat's samples: the 72-byte tail (the trailer's size, version 3 and
  the magic), then the index, the record whose footer sits at EOF − 78
  (31 ten-byte slots on the X5, slot k listing record k, so it starts
  at EOF − 388), then each listed record's 6-byte footer, which must
  repeat its slot's id, format and size. Everything is found from the
  end, so the `inst` box the X5 writes and a bare trailer read alike.
  The metadata record goes through a schema-less protobuf varint walker
  written by hand (`camera::pb`).
- **D15's style of limits**, listed under D15: the trailer, the index,
  the metadata and its strings, and each record read, each checked
  before anything is allocated for it; a record that would run into the
  index or past the file is skipped and counted, never followed; every
  error carries its part and its byte (in the file for the readers, in
  the payload for the parsers, in the string for the calibration
  parser); no input panics.
- **Inputs are `impl Read + Seek`**, so callers open the file
  themselves, an agent's beneath its root (D45). Every reader
  (`read_trailer`, `read_record`, `verify_companion`, and later the
  stitch profiles' list, load and save) calls `core::blocking::may_block`
  before anything else, even where it would answer without reading, so
  one called on the UI thread panics in a debug build (D34); the app
  reads only on its jobs. `companions` works on names alone and reads
  nothing.
- **telemetry-parser is not used in M3, not even as an oracle**:
  neither for the X5's trailer nor for DJI's calibration block, whose
  field numbers come from OpenOSV's `proto/dvtm_osmo360.proto`
  (Apache-2.0). PLAN's line is clarified, not amended. M4 still decides
  whether it parses the IMU (the Open item below).
- **What checks the walk instead**, on every file: the records' own
  footers, the index's place, and the calibration strings printed back
  byte for byte (M3.2's unit (b)). `samples_insv_trailer_parses` (Tier
  2c) holds Pat's 14 files to that and to a table of their records read
  from the bytes: records 1, 2 (absent from the 4K120 take, which wrote
  a sidecar), 3, 4, 9, 10, 11, 22, 28 and 29, every one but 1 and 10 on
  a 128 KiB boundary of the file, each trailer in an `inst` box of its
  size plus 8; the 14 take 0.017 s in a debug build on the cloud box (4
  Xeon cores, camera at opt-level 2).

Why: `deny.toml` forbids git sources, and crates.io's telemetry-parser
0.2.x predates the X5; its geometry is Studio-derived, and its DJI
`rig.rs` takes the `far_11` default and the 0.038 blend from hooking DJI
Studio (dji.md §11.2), which the M3 plan's rule 7 (4.1) keeps out. The
records' footers, the index and the byte-identical reprint check our
walk on every file without another parser. A reader that reads a few
hundred bytes from the end needs no FFmpeg, and takes whatever file an
agent's roots or the app's jobs opened.

Revisit if: a camera writes its trailer without an index (older
Insta360 bodies walk their records from the end) or without footers
(the Antigravity A1), which the reader refuses, the first as
`IndexFooter`, a footer at EOF − 78 that isn't an index's; or M4 takes
telemetry-parser up for the IMU.

*Updated 2026-12-02 by D73 (M3.16):* the stitch profiles came as
M3.16's `camera::profile`, and not as `impl Read + Seek` readers.
`read(r, stem)`, which takes an `impl Read` its caller opened, is the
one reader form, and agents call it on what their roots opened (D45);
the store's own calls take a path or a root their caller gives: `load`
opens its file through `core::fs::open_regular`, `list` reads the
camera's folder and loads each file in it, `save` writes through
`TempFile::persist_replace` (D16), and `mark_default` and `default_of`
write and read the `default` mark. What the Inputs bullet says of their
`may_block` holds: `read`, `load`, `list`, `save`, `mark_default` and
`default_of` each call it first, with words of their own ("reading a
stitch profile", "loading a stitch profile", "listing stitch
profiles", "saving a stitch profile", "marking a camera's default
stitch profile", "reading a camera's default stitch profile"), so one
called on the UI thread panics in a debug build; `edits`, which reads
nothing, calls none, and the window runs the others only off the UI
thread: `default_of` on the job that makes a new project, the rest on
its profile jobs.

## D63. The lens model: one canonical distortion under every reading, an inverse that repeats to 1e-12

*2026-11-01, M3 slice M3.3. The M3 plan, `docs/design/m3-plan.md`
sections 6.1 and 6.3, has the detail; this is what was built and why.*

**One canonical form.** `sphere::fisheye::Unified` is Mei's model, m =
(x, y)/(z + ξ), with one distortion, `Canonical`: five radial terms,
Brown's p1 and p2 with their r² extensions, and a thin prism of four,
13 in all. Every reading of the camera's terms maps onto it.
`Canonical::v3` takes V3's k1 to k3 and p1, p2. `Canonical::v6` takes
V6's d0 to d4 as radial and reads d5 to d12 through `V6Reading`, a
small generic space of 21 values (5 tangential readings: none, or
either pair order, with or without the d7, d8 extension; 5 prism
layouts: none, or d7 or d9 onwards, by axis or interleaved; d7's prism
only without the extension). No value is named after a source. The
shader will evaluate this form only (10.3), so a reading the Stitch
pane offers renders on the GPU as the CPU and the fit see it.

**The forward** is closed form. `project` is `None` past the model's
own end: the fold at acos(−1/ξ) for ξ > 1 (120° at ξ = 2), or where
z + ξ vanishes for ξ ≤ 1. It doesn't scan for an earlier fold in the
polynomial on every call; `limit_theta` finds that, and `Rig::build`
keeps θ_max inside it.

**The inverse** (CPU only) repeats one pass: strip the tangential and
prism terms at the current estimate, then solve m R(m²) = r_d by
Newton bracketed on [0, m(`limit_theta`)], falling back to bisection
when a step would leave the bracket or fails to halve. It stops when
the full forward's residual is under 1e-12 in plane units (about 4e-9
px at the X5's focal), at most 20 passes, and lifts in closed form,
η = (ξ + √(1 + (1 − ξ²)ρ))/(ρ + 1). Near the fold an early estimate
overshoots: a pass whose radial target lies past r(`limit_theta`)
takes the bracket's top and the passes go on, so a pixel truly past
the limit ends with its residual above 1e-12 and is `None`, while one
just inside it converges. Failing that pass outright lost every pixel
from 112.6° to 119° on Pat's numbers. `invert` (with the passes it
took and the residual it left) and `lift` are public, so that the
tests count passes, and the tests hold the count to the work: k passes
meet the residual, k − 1 don't, and a pixel past the limit runs all 20.
The method follows Gyroflow's `insta360.rs` (GPL-3.0-or-later,
attributed in the code), written from the plan's description.

**The limit.** `limit_theta` scans dr/dθ in 0.05° steps up to the
model's end and bisects within the step where the curve stops rising.
When the slope can't reach 0 below the end even with every positive
term dropped, it returns the end without a scan. On all four of Pat's
blocks (V3 and V6, both lenses) it is 120.000°, the projection's fold:
their polynomials alone would stop rising only at plane radius 0.78
(V3) and 0.70 (V6), past the fold's 1/√3 = 0.577.

**The limit, found once.** `unproject` finds `limit_theta` on every
call. On Pat's lenses at ξ = 2 that skips the scan, but any `KbLens`,
a lens at ξ ≤ 1 with a negative term, and Pat's own once ξ falls below
about 1.96 (V3) or 1.98 (V6), as 8.7's own fit could set it, scan up to
3600 steps a call. So `unproject_within` (on `Unified`, `KbLens` and
`LensModel`) takes the limit found once, or any smaller θ, past which
it is `None`, for callers that invert many pixels of one lens, such as
`theta_frame`'s searches.

**`KbLens`** applies its base after the polynomial, r = base(θ_d), as
`Lens::radius` does. Its inverse strips the tangential and prism terms
by the same passes, undoes the base in closed form, and runs the
Newton on the polynomial θ_d(θ) alone, bracketed on [0,
`limit_theta`]: through the base, a stereographic lens's pole at 180°
let a tiny step pass for convergence, 0.74 rad off. Its `limit_theta`
scans to 180°, the base's own fold included (90° of θ_d on an
orthographic base).

**The frames.** `fisheye::F` is the 180° turn about +x, diag(1, −1, −1)
with det +1, taking `Lens`'s frame (−Z forward, +y up) to Mei's (+z
along the axis, +y down) and back.

**Measured** on Pat's numbers to 119°, in a debug build: V3 takes at
most 6 passes, V6 read through every term 7, and any of the 21
readings at most 9. Residuals stay under 1e-12 and directions within
5e-11 rad. Three passes, Gyroflow's count, leave up to 7.3e-7 and
3.9e-7 rad on V3's two lenses and 4.8e-6 and 1.0e-6 on V6's at θ ≤
100° (up to 6.6e-3 px), which 6.3's 1e-7 rad refuses. 6.3's scaled
draws take 12 or 13 passes at 100,000 cases and up to 15 at the
corners of the draw (ξ = 0.5), so the tests bound them at 16, not the
plan's 10. `tests/unified.rs` runs its 14 tests in 5.2 s at 100,000
cases, of the 30 s it shares with the rig and rung 0. Each reading's
formula is written on the test side term by term from its fields; the
two sourced readings ({D5D6 with extension, D9 by axis}, and {D5D6, D7
by axis} with d4 = 0) are written as their sources state them; each
check has a control that must fail (three passes, swapped terms, a
reading that reads d7 and d8 twice, the base before the polynomial).

**Considered and not done.** Gyroflow's three passes (above); failing
a pass whose target overshoots (above); `project` scanning for the
polynomial's fold on every call (the scan belongs once per lens, in
`Rig::build`); a Newton through the base for `KbLens` (the pole);
readings named after sources (it would favour one, and video-types'
names come from a vendor's internals, 4.1 rule 7).

`theta_frame`, which bounds the feather, is M3.3's unit (b), in
`sphere::rig`. The shader's forward copy is not M3.3's: the slice has
no WGSL, and 10.3's `fs_rig` is M3.7's (a), which the app's viewer
takes up in M3.10.

Revisit if: a camera's polynomial folds inside its frame; a lens needs
more than 20 passes, or its tangential terms are large enough that the
strip stops converging; or a source states a V6 reading outside the
21.

*Updated 2026-11-10 (M3.4):* `Rig::weights` has a rule for a direction
that a lens covers and no feather weighs. 6.2's weight for a lens, 1 −
smoothstep(90° − h, 90° + h, θ) inside its mask, is 0 past 90° + h, and
the other lens can weigh nothing there either: where the lenses'
parallax or a tilt puts the seam's plane further past 90° on both than
the feather is wide (Pat's baseline puts it 0.46° past at q = 0.5 m⁻¹
and 3.1° at 3.34), or where one lens's θ_max is so near 90° that its
mask ends short of the other's band. All of that lies inside 11.2's
bounds for the feather, q and θ_max. Normalised, the two zeros left such
a direction black though a lens covered it. Now, where both feathered
weights are 0, the covering lens with the smaller θ takes the direction
whole, at a weight of 1, and where both cover it at one θ each takes ½.
Wherever a feather weighs, the weights are what they were, to the bit,
and a direction no lens covers stays at (0, 0). So the weights sum to 1
wherever a lens covers, and a stitch is black only where no lens covers.
Where both lenses cover such a direction the picture switches from one
lens to the other where their θ meet, as a feather of 0 switches at 90°.

Measured on a 512 × 256 equirect, with Pat's V3 numbers at 768² a lens
(the M3.4 review's probe): the old rule left 3304 of the 131,072 pixels
black under a feather of 0 at the default q of 0.5 m⁻¹, 6454 (4.9 %)
under a feather of 2° at q = 3.34, and 401 with θ_max at 100° and 91°
under a feather of 1°. The render tests hold both kinds on a 192 × 96
equirect, where the feathers alone leave black 337 pixels that both
lenses cover (a feather of 0 at q = 0.5) and 539 that one covers (θ_max
100° and 91°); those are their controls. Sphere's
`weights_lie_in_the_unit_interval_and_sum_to_one` holds the sum to 1 on
every rig of its pool, 28 of which have such directions about the seam,
with the old rule and the lens of the greater θ as its controls.

10.3's WGSL (M3.7, D66) must copy the rule, or the shader and the CPU
reference differ on that ring. Considered and not done: refusing such a
tune in `Rig::build`, which would need a floor on the feather tied to q
and the baseline (0.46° at q = 0.5 and 3.1° at 3.34 on Pat's numbers) as
well as a rule for θ_max; and leaving the ring black and saying so.
`sphere::rig`'s docs cite D64 for the rig, which is M3.5's and takes
this note over when it is written.

*Updated 2026-11-11 (review-fix slice):* "Every reading of the camera's
terms maps onto it" holds for V6, not for V3's tangential pair.
`Canonical::v3` takes V3's fourth and fifth terms as p1 then p2, as
synth's `brown` does, and nothing varies that order the way
`V6Reading` varies V6's. It is an assumption, taken from Gyroflow's and
video-types' V3 model (one author, [code] in `docs/formats/insta360.md`
§4.3) and OpenCV's omnidir, and no source contradicts it. Swapped on
Pat's V3 at 3840² under reading C, a pixel moves by up to 6.35 px (lens
0) and 10.2 px (lens 1) at 90° off axis, 7.39 and 11.86 px at 100°:
a first harmonic around the seam, mostly across it, which stage J's
free rotation largely takes up; the part along it (2.12 px on lens 0,
3.40 on lens 1, at 90°) is above the 0.3 px margin by which take 14
ranks V3 against V6. So the order bears only on plan 3.2's U7 (V3 or
V6), and a misread V3 scores worse, which pushes towards V6, U7's
default. Revisit if: take 14 scores V3 within a few pixels of V6; then
score both V3 orders.

*Updated 2026-11-12 (M3.5):* the weights rule in the note of 2026-11-10
is the rig's, not the lens model's, and D64 now holds it; the note stays
here for its measurements and controls.

*Updated 2026-11-14 (M3.7, D66):* the shader evaluates this form only,
as **One canonical form** said it would. `fs_rig` (`shaders/rig.wgsl`)
takes a Mei lens through `Unified`'s projection and then
`Canonical::rest`'s tangential terms with their r² extensions and the
thin prism, and a Kannala–Brandt lens through `KbLens`'s polynomial and
the same rest; `rig::pack` refuses a pair with one lens of each.
`tests/rig_shader.rs` and the dfish rows hold it to `render_rig_of` by
D32's reference rule, V6 readings and `dfish_kb_rig` among them. The
note of 2026-11-10 said 10.3's WGSL must copy the weights rule; it does,
as F025 rebuilt the rule about each lens's own band centre (D64's note
of this date), and `fs_rig_weights_light_the_ring_no_feather_weighs`
holds it, with 10.3's normalised weights, black where both are 0, as
its control.

## D64. Geometry is data: the conventions a camera's files leave open, as values with their status and evidence

*2026-11-12, M3 slice M3.5. A draft: M3.6 completes it with what its
fit on clips 8 to 10 finds, and M3.12 makes it final. The M3 plan,
`docs/design/m3-plan.md` sections 3.2, 5.3, 6.2, 8.6 and 11.4, has the
detail; this is what M3.3 and M3.5 built and why. It takes over the
weights rule from D63's note of 2026-11-10.*

What:

- **The conventions are values.** `sphere::rig::Geometry` holds one
  value of each convention a camera's files leave open, 3.2's U2 to U7:
  which calibration block reads which track, the canvas map, how the
  stored angles compose (`Extrinsics`), the axis of the 180° turn
  between the lenses, the sign of tz, `upright`, the generation (V3 or
  V6) and what V6's d5 to d12 mean. U1, the lens on the screen's side,
  is `Known.screen_side_track`. A `Geometry` carries its `Status`
  (provisional, settled, fitted or user) and its evidence, a sentence
  and a docs path. Settling a convention changes a table row, never the
  rig's code or the shader.
- **Our own spaces.** `EulerConv` is a generic space of 1152 values: 6
  axis assignments, 6 orders, 8 sign patterns and 4 quarter-turn roll
  offsets. It has no direction field: the inverse of a composition is
  the reversed order with every sign flipped, which the space already
  holds, so a direction field would list every value twice
  (`euler_space_has_1152_distinct_values`). `fisheye::V6Reading` is
  D63's space of 21. No value is named after a reader in the wild or
  copied from one: telemetry-parser's composition comes from Studio
  (4.1 rule 7).
- **Twins are one class.** The seam sees only the relative rotation, so
  values that predict the same one are twins, whose lens frames differ
  by a rotation common to both lenses. Stage G (8.4, M3.6) keeps only
  values that put block 0's lens within 5° of −Z. Among those, twins
  differ by a common quarter turn about Z, which `upright`, a quarter
  turn about −Z (0, +90°, −90° or 180°), undoes; 8.6's up-and-down rule
  sets it for the member a class reports. sphere's
  `euler_twins_are_quarter_turns` (M3.3) holds that.
- **Two compositions.** `spherecut_synth::lens::compose` builds the
  same rig from 6.2's text with its own code, sharing none with
  `sphere::rig` (4.1 rule 2), and rung 0 checks one against the other.
- **The table.** `camera::insta360::known::lookup(model, firmware)`
  finds the entry by the model a file's field 2 names and the firmware
  field 3 names. A firmware the entry's `measured_on` doesn't list gets
  the entry as provisional, with evidence that says so; a model with no
  row gets the X5's, provisional, with the notice "geometry assumed from
  the X5". `stitching` takes the generation from field 136. The X5's
  row is 3.2's Meanwhile column with a placeholder for the extrinsics,
  the identity `EulerConv` with the −90° roll offset: provisional, with
  the evidence "placeholder until the fit", and `stitchable: true`.
  probe's `geometry {status, evidence, notice}` and doctor `--file`'s
  "geometry provisional" show it. The notice reaches a user: probe's
  `geometry.notice`, frame's `stitch.geometry.notice`, and a
  `geometry_assumed` warning on a pair frame stitches. A row with
  `stitchable: false` is refused in one set of words
  (`Known::refusal`), frame's `not_equirect` and a `missing` line of
  doctor `--file`'s, which is then not stitchable.
- **A user's values.** `spherecut frame <insv> --reference --geometry
  binding=…,canvas=…` (and turn, tz, upright and generation) applies its
  values over the table's entry with the status `user` and the evidence
  "--geometry <given> over the table's entry (<the entry's evidence>)";
  frame's JSON reports it as `stitch.geometry`. The Euler and V6 spaces
  and fitted values have no key of their own: choosing among them is
  the fit's (M3.6's `rig-fit`). `file=PATH` (M3.6) takes a whole
  geometry, as `rig-fit --json` writes it or as a `Geometry`'s own
  JSON, in the entry's place, with the other keys over it and the
  evidence "--geometry <given>: the file's geometry (<its evidence>) in
  place of the table's entry", since the entry's is then of a geometry
  nothing was rendered under.
- **The weights where no feather weighs.** 6.2's weight for a lens, 1 −
  smoothstep(90° − h, 90° + h, θ) inside its mask, is 0 past 90° + h,
  and the other lens can weigh nothing there either: where parallax or
  a tilt puts the seam's plane further past 90° on both lenses than the
  feather is wide (Pat's baseline puts it 0.46° past at q = 0.5 m⁻¹ and
  3.1° at 3.34), or where one lens's θ_max is so near 90° that its mask
  ends short of the other's band. Normalised, the two zeros left such a
  direction black though a lens covered it. `Rig::weights` gives it
  whole to the covering lens with the smaller θ on its own
  parallax-corrected ray, at a weight of 1, and ½ to each at equal θ.
  Wherever a feather weighs the weights are what they were, to the bit,
  and a direction no lens covers stays at (0, 0), so the weights sum to
  1 wherever a lens covers and a stitch is black only where none does.
  Where `feather_at` shrinks one lens's h and the θ meet inside the
  wider band, the switch falls on that band's end, not where the θ
  meet, and that is kept. M3.7's WGSL (10.3, D66) copies the rule as
  built, comparing θ (cos θ will do), not θ − h, held to sphere's
  mirror-pair test of the tie. D63's note of 2026-11-10 has the
  measurements (3304 of a 512 × 256 equirect's 131,072 pixels black
  under the old rule at a feather of 0 and q = 0.5 m⁻¹), the controls,
  and what was considered: refusing such a tune in `Rig::build`, and
  leaving the ring black and saying so. F025 moved each band's centre
  off 90° and judges the rule by θ − c_b (the note of 2026-11-14).

What later slices add:

- M3.6 always replaces the placeholder with what clips 8 to 10 show,
  whatever 8.6's rules decide (the decisive value, the redirect's, or
  the best candidate as "best of N, not decisive"), and keeps the
  placeholder, with `stitchable: false`, only if clips 8 and 10 fail
  the gross rule; the app then shows such files as lenses (13.2). It
  adds the fit's stages, its evidence and the X5's row here.
- Projects store their geometry (schema 2, D68, M3.9), and only an edit
  changes it (11.4), so an old project renders the same bytes until Pat
  accepts a newer entry.
- M3.12 settles the X5's row on takes 14 and 15, and this entry is then
  final.

Why: seven things are unknown (3.2's U1 to U7) and the readings in the
wild conflict (`docs/formats/insta360.md` §4.5). Our own spaces keep
provenance clean, and two compositions written from 6.2's text check
each other. Storing keeps old projects' bytes. A placeholder that
outlived the fit could show Pat a lens upside down, so M3.6 always
writes an entry, and what is stitched before then says "placeholder
geometry".

Considered and not done: a direction field on `EulerConv` (every value
twice); values named after readers in the wild (it would favour one,
and some come from a vendor's internals); geometry as code for each
camera (a firmware update or a later body would need a release, not a
row); `--geometry` keys for the Euler and V6 spaces (a user would
choose among 1152 values by eye; M3.6's `file=` takes the one a fit
chose, whole).

Revisit if: a camera composes its angles outside the Euler space (it
lands as `Extrinsics::Fitted`, 8.7); clips 8 and 10 fail the gross
rule; or takes 14 and 15 contradict what clips 8 to 10 showed.

*Updated 2026-11-14 (M3.7, F025):* each lens's band is centred where it
sees the seam, not at 90°. At q > 0 lens b, its centre at p_b, sees the
seam's plane δ_b = atan(q p_b·a_b) past 90° (0.46° on the X5's baseline
at 0.5 m⁻¹, 3.06° at 3.34), so 6.2's feather about 90° left a band where
both lenses weigh only 2(h − δ) wide, 3.89° of a 10° band on x5_like at
3.34 m⁻¹, and at a feather of 0 a ring that both covered and neither
weighed. `Rig::band_centre` gives c_b = 90° + δ_b, and `Rig::weights`
blends over c_b ± h_b, with `Rig::feather_at`'s h_b = min(h, max(room_b,
0.5°)), not below 0, and room_b = min(θ_max, θ_frame) less the margin's
angle at the footprint's LOD less c_b. Where no feather weighs a
direction a lens covers, the covering lens nearer its band's centre, by
θ_b − c_b, takes it whole, ½ each at a tie: where the δ_b are equal that
is the lens of the smaller θ, as the bullet above has it.
`Tune::feather_deg`'s bound keeps no δ, since `feather_at` shrinks h
where the band would pass the mask. On the same rig the band is now
10.052° on average across the seam (sphere's
`the_blend_band_is_2h_wide_at_the_closest_stitch`, 10.0518° to 10.0523°
by azimuth, with 7a06482's weights at 3.89° its control), and render's
`reference_rig.rs` holds the stitch apart from 7a06482's weights (116
pixels, 909 f16 steps, in the ring's step case; infinitely far they
agree exactly, which is held too). `fs_rig` copies the rule as built
(D66).

*Updated 2026-11-28 (M3.6's first commit, F021):* where this entry says
the sign of tz, `Geometry` now holds the translation's reading, as
stored or the camera centre −Rᵀt, and `--geometry` takes
`tz=as-stored|camera-centre` (D68's note of this date). The X5's row
is as stored, as before.

*Updated 2026-11-28 (M3.6, the fit and the X5's row):* M3.6 completes
this entry; M3.12 makes it final. The fit's notes are
`docs/research/m3/fit-clip8.md`, `fit-clip9.md` and `fit-clip10.md`.

**The fit.** `render::seam::fit` (plan 8.4 to 8.6) runs three stages on
a clip's decoded frames. Stage G scores every candidate, each binding,
turn axis and `EulerConv` (4608, of which the 2304 that put block 0's
lens within 5° of −Z are scored), on small luma pictures of the band,
and keeps those near the best. Stage F fits the relative rotation, the
relative centre and a common scale to the strips' shifts on the frames
at rest, with the depth free in each 15° sector on a wall or a turn.
Stage J sorts the survivors into classes, a class being the candidates
of one binding that agree in the directions stage F determines, and
asks 8.6's questions under the decisiveness rule. `fit::verdict` is
8.6's rules as one function: one or two reports in, a table entry out,
always. `rig-fit` (cli, behind the `fit` feature) runs it on a file and
prints the row; `cargo xtask fit-matrix` holds it to planted truths
(8.5). Nothing applies what it finds: a person reads the entry and
writes the row.

**What the clips showed.** These are the first run's numbers, from the
placeholder, on which the row was written, as its rerun at `0510bea`
after the fix round gives them. The gross rule held on clip
8 (stage G's best band NCC 0.652) and on clip 10 (0.718), so the row is
stitchable.
Clip 9, handheld, has 2 frames at rest of the 127 scanned, and its fit
is refused in the fit's own words, which is what its note records.
Nothing else is decisive: σ, the larger of the five sets' spread, the
bins' standard error and 0.05 px, is 0.318 px on clip 8 (0.155 px for
Q6) and 2.0 px on clip 10 (1.996 px; 2.289 px for Q6), and no
runner-up to any question lies the 5 σ past the best that condition
2's margin asks. Clip 8 determines no rotation at all (each tilt and the roll
trade against its sectors' free depth on the few bins it has), so its
576 survivors of each binding are one class, fitting to 0.109 px bound
directly and 0.146 px reversed. Clip 10 measures the relative roll
alone, 0.476° ± 0.010°, and ranks eight classes from 1.14 px to 4.85
px, the placeholder's last.

The Tier 2c gate (`rig_fit_clip8_10_provisional`) then ran the fit from
the row, with clip 10 on ten frames of its own coarser scan. Neither
clip's answer is stable. Under the row one more of clip 8's frames
counts as at rest (frame 60, whose turn sits on the 0.02° limit), and
with it stage F measures clip 8's relative roll to 0.19° and stage J
tells eight classes apart where it had two. On the gate's frames clip
10 has four classes, a direct one first, and its best reversed class
holds the placeholder with the row. Nothing is decisive on either run.
One number sets the row apart: under it clip 8's frames at rest show 14
to 16 informed bins at a median NCC of 0.94 to 0.96, where the
placeholder's strips gave 9 to 10 at 0.87 to 0.93.

**The other Tier 2c checks on the row.** The image circle's passes
(U13): both lenses read as A, B and C on clip 8, and on clip 10 track
0 does and track 1's standard error can't tell the readings apart. The
two others pass under the rules the fix round settled for them (the
note of 2026-11-29 below), each for what it measures.
`samples_lens_offset_is_zero` fails where an offset other than zero
between the lenses' frames beats zero by 5 σ, or where fewer than two
windows qualify. On clip 9 zero is lowest in all four
windows, and its margins at the four k ≠ 0, over the four, lie 1.9 to
2.8 σ above it; on clip 10 the sweep tells nothing apart; and
the part of a frame it regresses is zero within its error on both
(−0.07 ± 0.07 and 0.15 ± 0.15). No offset was found and none is
written; nothing is decided at 5 σ either, so P-TRK's pixel half stays
open (`fit-clip9.md`). `samples_thumbnail_orientation` holds the
rotation between the camera's own thumbnail and our stitch to a tilt
about a horizontal axis: its twist about the vertical under 1°, the
tilt printed and not judged. It registers 14.5° off, a twist of −0.88°
and a tilt of 14.48°, where our stitch turned a quarter turn about the
vertical (+89.1°) or with its lenses swapped (+179.2°) fails the 1°.
The camera stands tipped 14.1° by its own
accelerometer, and the registration's two tilts (13.1° and 6.2°) are
the accelerometer's (12.6° and 6.3°) to half a degree: the thumbnail is
levelled by gravity and our stitch isn't, which is why the tilt is not
judged. A still of
clip 8 under the row is the right way up, and where the seam crosses
the wall's boards the row joins lines that the placeholder's stitch
breaks in two. The clip has no text on its wall, so 8.8's reading of
handedness (the review's F026) waits for a clip that has
(`fit-clip8.md`).

**The row** (`known.rs`), each value by its rule:

- binding reversed (U2), kept: the seam doesn't tell the two apart.
  Take 15 settles it.
- canvas map C (U3), kept: neither clip ranks A against C. On clip 8's
  first run both fail the check on the sectors' depths
  (`suspect_scale`, the review's F017): A and B put nothing farther
  than 0.76 m, C puts a sector behind infinity. On its run from the row
  neither fails; A and B put the farthest sector at 2.5 m and C at
  1.15 m, where the stated depths reach 3 to 5 m, which leans to A or B
  and settles nothing. Reading D is left out by the image circle (U13,
  `docs/formats/insta360.md` 4.4).
- the stored angles composed as yaw about Z, pitch about Y and roll
  about X negated, in that order, with the −90° roll offset, and block
  1 turned about Y (U4): the simplest member that the best reversed
  classes of both clips hold on the first run. It is "best of 2
  classes, not decisive", and the fit started from it keeps it.
  Its relative rotation is (−0.30°, −179.90°, −1.00°), 1.21° from the
  placeholder's, of which 1.07° and 0.34° are tilts no clip measured.
- the translation as stored (U5): the physical prior. The camera-centre
  reading ranks first on both clips, never by the margin.
- V6 (U7: field 136 = 4), read radial only (U6): the reading the
  classes were judged under, kept where Q5 is open. The readings'
  predicted fields lie 1.4 px to 30.9 px from the best's, so d5 to d12
  are not "not measurable" in 8.6's sense; the residuals tell none from
  the best by the margin on these clips, and U6's reading is take 14's.
- upright 0: indoors and under a porch the horizon rule passed no
  quarter turn, so the placeholder's up and down is kept.
- provisional, with the evidence `rig-fit --known-row` prints from the
  row (the note of 2026-11-29 below).

**Three of 8.6's rules, as built.** Each was found on clips 8 and 10,
by a row that would have been wrong or by the gate, and each has a
test.

- *Up and down where the rule picks none.* Twins differ by a quarter
  turn about Z that `upright` undoes, and 8.6 has the up-and-down rule
  set it. Where the horizon rule passes no quarter turn the fit gave
  every candidate one common turn and the verdict wrote 0, which laid
  clip 8's stitch on its side under a member a quarter turn from the
  base. Now each candidate takes the quarter turn that holds the base
  geometry's nadir below its own rig (`Run::upright_of`), and the
  verdict keeps that turn, saying "open at …, which keeps the base's up
  and down". Where the rule and record 2 disagree, the horizon rule's
  turn is kept and said to be open
  (`a_rule_that_picks_no_turn_keeps_the_bases_up_and_down`).
- *The member is of the binding kept.* Q2b's redirect keeps the base's
  binding where the seam can't tell, while the class stage J names may
  be of the other. Clip 8 named its direct class and clip 10 a reversed
  one, so the two shared no member, and the entry was clip 8's simplest
  of 576 with its binding swapped, in the class clip 10 ranks last. The
  member now comes from the best class of the binding kept: the
  simplest it shares with the second scene's best class of that
  binding, else its own simplest
  (`the_member_is_of_the_binding_kept`).
- *A fit that starts from a member keeps it.* 8.6 takes the simplest
  member of a class, and `rig-fit` starts from the table's row. The
  row isn't the simplest of its class, so the gate's run from the row
  wrote a simpler member of the same two classes (yaw about Y, pitch
  about Z, nothing negated), and its run from that one wrote a third
  (no roll offset, the turn about X): no row was the entry of its own
  run. The verdict now takes the base's own member where the base is
  one of the members it may take, and the simplest otherwise
  (`verdict::pick`, `a_fit_that_starts_from_a_member_keeps_it`). A
  class's members are what the fit can't tell apart, so nothing it
  found moves the base off itself. The cost is to the gate: it now
  holds that the row is among the members both clips' best reversed
  classes hold, and no longer that one row alone follows from the
  clips. The placeholder would pass as well: on the gate's frames clip
  10's best reversed class holds it, and a fit of clip 8 started from
  it has seven frames at rest and one reversed class of 576, which
  holds it too.

**What follows from a row that moved.** A project made under the
placeholder keeps it: its geometry is stored (D68), and
`provisional_geometry` says the table now has "a different guess", with
the row's evidence (render's `an_old_project_renders_the_same_bytes`
holds the bytes, with the placeholder written out by hand). A synthetic
file is drawn under what synth plants, which is no longer the row read
with `binding=direct`: tests give it the planted geometry explicitly,
through the boundary's `geometry`, `frame --geometry file=` or synth's
`project::planted_geometry`. And a camera the table refuses to stitch
has words of its own in the agent's tools (plan amendment 10's
"Handed on"): `still::pair_reads` is false for it,
`check` and `still::equirect_doubt` say why in `Known::refusal`'s
words and that it is shown as its lenses, and `look` shows the lenses
with a `not_stitchable` warning in them. `project create` still makes
it the `dual_fisheye` source media's `camera_source` gives, and a
check of that project is `not_yet`, whose next is look or frame: what
a project holds of a refused camera is M3.10's and M3.11's (plan
amendment 9). No camera's row refuses; a row of no camera
(`known::REFUSED_FIELD_2`) is the tests' seam.

Considered and not done: clip 10's own first member, with the yaw
negated in place of the roll (it is as simple, 1.32° from the row, and
clip 8's listing puts the row's first; the tie is take 14's);
`Extrinsics::Fitted` from stage F's refinement (both tilts are
undetermined on both clips, 8.7); keeping the placeholder as the best
guess (the entry says always replace it, and clip 10 ranks its class
last of eight); refusing to stitch until takes 14 and 15 (the gross
rule held on both clips); a canvas map D (no lens's image circle points
at it); writing either entry the gate's runs gave before the verdict
kept its base (neither was the entry of its own run, and the second
has no roll offset, which D68's note on the tune's frame rests on); a
`rig-fit` that takes its base from a file, so that the gate could
always start from the placeholder (not tried: it would hold the row to
one run again, on whichever ten frames of clip 10 the gate picks).

Revisit if: take 14 measures the tilts or ranks another class first;
take 15 gives the other binding; a stitch under the row shows what one
under the placeholder didn't; or a row must again be the one entry its
clips give, which needs a fit whose base doesn't follow the table.

*Updated 2026-11-29 (M3.6's fix round, R17):* the row's evidence was
written by hand, "best of 2 classes on clips 8 and 10, not decisive;
provisional until takes 14 and 15" with the note's path, where
`rig-fit --known-row` printed the verdict's sentence and "rig-fit's
report" with the path the `--json` report was written to, a path of
the machine the run was made on. `rig-fit` now takes `--note`, the
note's path from the repository's root under `docs/`, which the
entry's evidence ends with in place of the report's, and
`--known-row` needs it, so that the row it prints is the one the
table takes. The row's evidence is what the Tier 2c gate's run from
the row prints, with `--note docs/research/m3/fit-clip8.md`: 8.6's
rules as they fired, without their numbers ("Q6 best of 8 classes,
not decisive, with the base's own of its 108 members", the run from
the row's), and the note's path, pasted as printed; the gate
(`rig_fit_clip8_10_provisional`) holds the row's evidence to it word
for word, as it holds the conventions. The evidence is longer than the
summary was, about 470 characters, and every place that shows the
table's evidence shows it whole: probe's `lenses` and `geometry`,
frame's `stitch`, and `provisional_geometry`.

*Updated 2026-11-29 (M3.6's fix round, R1, R3, R14 and the gates):*
three of the verdict's rules now say and do what 8.6 asks, and two
gates have the rules they keep.

- R1. A `Fitted` entry, where no candidate predicts the rotation
  measured, is read under the group it was measured on: that group's
  binding, and under the up-and-down rule the quarter turn that holds
  the nadir below the rig the fitted extrinsics build, which keeps no
  stored angles (`Judge::fitted_under`). It took the first class's
  member's binding and upright, chosen for a rig with stored angles,
  which on clip 8's leading member put the nadir 89° from −Y.
- R3. Q5's "d5 to d12 not measurable" is 8.6's rule: it fires only
  where every V6 reading's predicted field lies within σ's floor,
  0.05 px, of the best's (`ReadingRow::apart_px`). It fired where the
  residuals missed the margin, which on take-14-like data settled
  RadialOnly 5.8 σ worse than the best. Where the fields differ and no
  reading wins by the margin Q5 is open, "best of 21, not decisive, and
  the reading the classes were judged under is kept", and the entry
  stays provisional. On clips 8 and 10 it is open, the fields 1.4 px
  to 30.9 px apart; the row's reading is radial only, as before.
- R14. Q6's text names the members the pick was among: "the simplest
  of the 108 of its 576 members the second scene's class holds too"
  where the second scene narrows them, "of its 108 members" where it
  doesn't. It said "of its 576 members" of a member that isn't the
  class's simplest.
- The gates. `samples_lens_offset_is_zero` fails where some k other
  than 0 beats k = 0 by 5 σ, an offset found, which it names with its
  margin, and where fewer than two windows qualify, which measure
  nothing; otherwise it prints "not decided at 5 σ" with each window's
  margins and passes. `samples_thumbnail_orientation` holds the
  registration's twist about the vertical under 1° and prints its tilt
  unjudged. Both pass on clips 8, 9 and 10 (`fit-clip8.md`,
  `fit-clip9.md`).

Rerun at `0510bea`, the fit from the placeholder writes the row's
conventions, `upright` Zero among them, and the gate's run from the row
prints the row as committed, its evidence too; nothing in the row
moved. The evidence's Q6 phrase moves with clip 10's frames where no
convention does: from the row with the first run's ten frames of clip
10 as the second scene it reads "with the base's own of the 24 of its
108 members the second scene's class holds too". The row holds the
gate's. `FitReport` and the verdict's `Entry` are version 2 (R3).

*Updated 2026-11-29 (M3.6's polish round, P1):* the row's evidence is
a sentence for people, which the verdict builds beside the rules' full
text. The full text named "the base", which is the row itself on the
gate's run and which no reader of the table sees; it carried counts
of classes and members that move with the frames a scene is fitted on
where no convention does; and it spelt values as the code does
("tz AsStored", "open at Zero"), all of it shown whole by probe,
frame's stitch, doctor `--file`, look and `provisional_geometry`. The
entry's geometry now holds the sentence, which the row takes as
`rig-fit --known-row` prints it: the scenes as `rig-fit`'s kinds name
them and as stand-ins where they are (two reports in the open are one
take at two headings); each rule's clause, what it settled on or what
it found, in the plan's words where it has them, such as
"indistinguishable at the seam", in the order the fit lists its
questions, which is 8.6's table's but for Q5 before Q6; the questions
left open; the status; and the note's path. A redirect that is its
row's last word on the takes says what the row took ("V3 or V6 is V6,
the one the file marks in use"; "the translation is read as stored,
its two readings not told apart"), so a settled entry's evidence names
no question open. It reads nothing else, so it has no count, and the
run from the placeholder and the gate's run from the row print the
same words. On clips 8 and 10 it is "On
stand-in clips, a wall and a turn: the lenses stitch; the lens order is
indistinguishable at the seam; the V6 reading, the lens angles, V3 or
V6, the translation and up and down are open. Provisional until takes
14 and 15. docs/research/m3/fit-clip8.md", 255 characters. The rules'
full text, with the counts, is the entry's new `ruling`, which
`rig-fit` prints on its `entry:` line where it printed the evidence,
and the notes quote; `FitReport` and `Entry` are version 3. Media's
`superseded` still compares a provisional entry's evidence: a
different evidence now means a different reading of the rules, not
another count, and a change that moves a convention while every rule
fires as before no longer shows in it.

*Updated 2026-11-30 by D69 (M3.11):* what a project holds of a refused
camera ("M3.10's and M3.11's", above) is settled. The project keeps the
`dual_fisheye` source `project create` made, and every renderer refuses
it in the table's words (`Known::refusal`, as the probe report's
`camera_file.table_refusal` holds them), by one rule
(`spherecut_export::source`, `Refusal::CameraRefused`): agents' `look`,
`compare`, `check` and `render` with `not_equirect`, whose `next` is
"look at the project's media file to see its lenses", `spherecut
render` and `frame --project` with `not_equirect` too, and the window's
export, which shows the words with Start off. No
camera's row refuses yet, so `known::REFUSED_FIELD_2` is still the
tests' seam: the window's
`a_refused_cameras_projects_export_is_refused_in_the_tables_words`, the
agents' `a_refused_cameras_project_is_refused_in_the_tables_words` and
the CLI's
`a_refused_cameras_project_is_refused_in_the_tables_words_in_render_and_frame`
write it into a file's trailer. The export's own
`a_refused_cameras_media_is_refused_in_the_tables_words`
(`spherecut_export::source`) plants words of its own in a probe
report's `table_refusal` instead, standing in for the table's, without
the seam (corrected 2026-12-01, M3.11's fix round, R31).

## D65. The seam signature and the attribution matrix: the instrument measures what the geometry predicts

*2026-11-10, M3 slice M3.4. The M3 plan, `docs/design/m3-plan.md`
sections 3.4, 4.2, 8.1 to 8.3 and 10.4, has the detail; this is M3.4's
half as built, the instrument and the proof that it measures what the
geometry predicts, as the slice stood after its review. The fit that
reads it (8.4 to 8.6: the stages, the decisiveness rule, σ, `rig-fit`
and `fit-matrix`) is M3.6's, and this entry gains that half then. D64 is
M3.5's. What the shader (M3.7, D66) and the fit have to take from here
is listed under "For the shader" and "For the fit".*

What:

- **One implementation.** `render::seam` is the instrument, and it
  samples through the CPU reference, never through the shader it will
  judge (4.1 rule 2). The tests call the functions that `rig-fit`,
  Measure seam and `look seam` will call, so the numbers Pat and an
  agent see later are the numbers these tests hold.
- **The stitch on the CPU.** `reference::render_rig` is 10.3's stitch in
  f64: for each lens the parallax-corrected ray through the lens's
  model, a footprint from the pixel's own four half-pixel rays and its
  LOD, the mask at that LOD, trilinear taps, the lens's gain in linear
  light, then the blend by the rig's weights. The weights sum to 1
  wherever a lens covers (D63's note of this date), so the stitch is
  black only where no lens covers. `RigDebug` writes a lens alone, the
  weights or the seam difference (debug modes 4 to 7).
- **A pair made ready once.** `reference::LensPair` is a pair's two
  pictures made ready to sample: each track's planes as the shader sees
  them, clamped at their edges, with their mip chains in f64, and
  nothing of a rig, neither its binding nor a gain nor θ_max.
  `render_rig_of` and `seam::strips_of` take the pair and, with each
  call, the rig; `render_rig` and `strips` make a pair and call them.
  The tests hold the two ways to the same pictures and strips, bit for
  bit, under two rigs on one pair. The chains are most of what a small
  picture or a strip costs (under "What it costs"), so whatever tries
  many rigs on one pair of frames, as the fit will (8.4), makes the pair
  once.
- **The masks** for the weighted metrics (D32's M3.4 note):
  `band_weights`, a band of angles off the seam's plane, and
  `lens_coverage`, where a lens's mask covers. A check takes the true
  rig's mask, so that a hole a wrong model leaves counts against it.
- **The strips.** `strips` unwraps the band about the seam through each
  lens alone, sampled as `render_rig` samples, with no gain and no
  rounding to f16. A strip's pixel (i, j) looks along `StripSpec::dir`
  at (i + ½, j + ½), and a sample outside its lens's mask is marked
  invalid, never clamped. Tier 1's are 3.81 px a degree (the X5-like
  source's own scale across the seam at 768²) over ±8°, 1372 × 61
  pixels; Tier 2's, for footage, 8 px a degree, 2880 × 128.
  `strip_coverage` gives each strip's valid samples for a rig and a spec
  with no picture sampled, for a strip drawn another way on the same
  grid.
- **A bin's shift.** `bin_shifts` measures, in each 5° of azimuth, how
  far lens 1's strip sits from lens 0's: both strips smoothed alike (a
  5 × 5 binomial blur under a cubic B-spline), a coarse search of ±3° by
  NCC over whole pixels, then three Lucas–Kanade steps on patches
  normalised for gain and bias. A bin carries its shift, in degrees
  across the seam and along it; its 2 × 2 information, so that a line
  informs across it only; its NCC; each lens's contrast over the patch;
  and the median log gains by channel. A bin with nothing to measure a
  shift from is invalid, its shift NaN and never a zero: fewer than half
  its patch's samples usable on both lenses, a contrast under 0.2 % on
  either, gradients that carry no shift (a flat patch, or a ramp), steps
  that haven't settled to a tenth of a pixel, or steps from a
  neighbour's shift that end at no match of the bin's own.
- **A valid bin may have no information.** Under noise a flat patch, or
  a ramp, has a best match in its noise and settles on it: the bin comes
  back valid, with a shift of several pixels that means nothing. Two
  rules take such a bin's information and leave it valid. The noise
  floor: a bin measures with information only where the texture of its
  normalised patch (the greater eigenvalue of its normal matrix, per
  sample) is at least 3 times its mismatch, 1 − NCC. The lesser
  eigenvalue is held to the same, so a horizon across a noisy sky
  informs across itself and not along. The interior: the smoothing makes
  the three samples at each edge of a patch partly of what lies past it,
  so the patch less those is held to the same floor by itself, and a sky
  bin beside texture, or one whose rows lie just past it, has no
  information. A bin under either rule stays valid, with its shift, NCC,
  contrasts and log gains, and its information is all zero:
  `BinShift::informed` is false, no neighbour takes its shift, and
  `signature` fits nothing to it. It still counts in `valid_bins`, in
  the median NCC, which only a bin that claims a match can lower (8.2's
  gross failure), and in the log gains, where a flat patch is as good as
  any. So 8.3's "a textureless bin is marked invalid, never zero" holds
  of a bin with no texture at all, and of every shift, which is never a
  made-up zero. Under noise it doesn't hold as written: what tells a
  reader of the bins to leave one out is its information, not `valid`.
- **The information's unit.** `BinShift::info` is in degrees⁻²: the sum
  over the patch's samples of the squared slope, per degree of shift, of
  lens 1's patch once its gain and bias are normalised out. It holds the
  texture's shape and the number of samples, and leaves out the patch's
  contrast and the noise's scale: a patch at a fiftieth of the contrast
  has the same information and, under the same noise, fifty times the
  error. `BinShift::contrast` (each lens's standard deviation of luma
  over its mean, off the smoothed strips) is there to weigh or gate by,
  and in the information's units a bin's own mismatch is 2 (1 − `ncc`).
- **The signature.** `signature` fits, to the bins with information and
  weighted by it, across(φ) = a0 + a1 cos φ + b1 sin φ + a2 cos 2φ + b2
  sin 2φ and along(φ) = c0 + c1 cos φ + d1 sin φ, and gives each term's
  standard error (`term_se_deg`), what the fit leaves, the valid bins
  and how many of them had information (`informed_bins`), the median NCC
  and the log gains. A term is NaN only where the bins leave the fit
  short of rank for it, to 10⁻¹⁰: that marks rank, not conditioning.
  Bins on one side of the ring leave every term finite and some of them
  worthless, and only `term_se_deg` tells those apart (under "For the
  fit").
- **The prediction** (8.3's step 1) is the tests' own,
  `tests/common/predict.rs`: for a truth and a model, the shift each bin
  should show, point by point in f64 through the model's forward and the
  truth's inverse, with no images. A bin is predicted only where every
  point of its patch has its shift inside the estimator's coarse search,
  ±12 px on each axis at Tier 1: `bin_shifts` gives one shift for a
  whole patch, so a bin whose mean lies inside the search while its
  farthest points lie past it is no bin to hold the estimator to.
- **Rung 1 and the matrix** are one binary, `tests/instrument.rs`, so
  that they share the lens pictures: synth's `SeamLines` and `Grid` at
  frame 0, each infinitely far and on a sphere of 1.5 m, through the
  X5-like camera at 768² a lens; and `SeamLines`, infinitely far,
  through its Kannala–Brandt twin. That is five scenes. Each picture is
  coded as the X5 codes it, each pair is made ready once, and
  `render_rig_of` stitches it into a 512 × 256 equirect, held to
  `render_view_ideal`.
- **Rung 1's rules** (4.2). On each of the five scenes: more than 12°
  from the seam, and for each lens alone over its coverage, PSNR and
  SSIM at or above floors blessed 1 dB and 0.005 under what the true rig
  measured, with wrong models failing them (of the near pairs, the
  stitch at q = 0); and in the band of 90° views of 256² on each side
  seam and pole, the stitch at most 1 dB under the better lens alone,
  with lens 1 turned 0.5° failing it on each view. A lens alone is black
  past its coverage, so its SSIM is taken over the windows that lie
  whole inside the coverage. On the seam, which is measured on
  `SeamLines`' three pairs (infinitely far, at 1.5 m and through the
  Kannala–Brandt twin) and on neither of `Grid`'s: every bin measured,
  the strips within 0.1 px rms of each other, every term under 0.03° and
  a median NCC of 0.5 or more. On `SeamLines` infinitely far alone
  (`Grid`'s lines clip), with lens 1 at +0.5 EV and +5 % red, a step
  across the seam under 1 LSB once `render_rig`'s gains are the inverse
  of the signature's log gains. Both lenses turned 0.5° about +Y, the
  common-mode control, pass every seam check on `SeamLines` infinitely
  far and fail the comparison with the ideal: each pattern's floors, and
  on `Grid` the true stitch scores 3 dB over it.
- **The floors** are blessed by D32's rules into
  `tests/goldens/instrument.json` (`SPHERECUT_UPDATE_GOLDENS=1 cargo
  test -p spherecut-render --test instrument`): written only when all
  seven tests pass and every control fails, and a floor lowered by more
  than 0.5 dB (0.0025 of SSIM) only under `=lower`. The manifest holds
  each control's numbers beside the floors, the common-mode control's in
  a row of its own, which has no floors.
- **The band's stripe.** Of each 256² view only the 48 columns (on a
  pole, rows) that hold the band are rendered, as the view framed in a
  smaller target. The band check reads no other pixel; the test holds
  the stripe to be the whole view's pixels to the bit, on a side seam
  and on a pole, and the band to lie inside it.
- **The matrix** (8.3): 24 planted errors that the search holds. For
  each, the strips' shifts lie within 0.05 px rms of the prediction, the
  largest term is the one the prediction names, every term the geometry
  doesn't couple to it stays under max(0.03°, 15 %), and a coupled term
  comes at the predicted ratio, within 0.03. Where the prediction gives
  two named terms one size within 0.03°, the images may put either first
  (lens 0's V6 terms read as `RadialOnly` are predicted 0.9692° on c1
  and 0.9667° on b1), and the ratio's rule holds the pair. Each also
  fails rung 1's 0.1 px. Each is held over all 72 bins, predicted and
  measured; the tracks swapped over the 44 whose whole patch the search
  holds, which leaves out the 28 bins within 35° of φ = 0° and 180°. The
  two depth rows name d1 with a0 (below). The model with nothing
  planted, at both depths and on both V6 and Kannala–Brandt lenses, and
  the common-mode control land nowhere; gains off land on the log gains
  and nowhere in the geometry.
- **The pixel.** 8.3's 0.05 px and 4.2's 0.1 px are the strip's own
  pixels, 3.81 a degree both ways. 3.4's rows are the source's at 768²,
  3.81 a degree across the seam and 6.0 along it, by which a field that
  lies along the seam is 1.57 times its figure in strip pixels.
- **The matrix's controls.** Each rule of step 3 has a control held to
  break that rule and no earlier one: the yaw's field read as no shift,
  and as a roll, which the prediction doesn't name; the yaw's measured
  terms against the pitch's prediction, which land on a1 for b1; a named
  term two bounds under the prediction's largest made the largest in the
  images, which the rule for two terms of one size doesn't pass; lens
  1's centre 2 px off read as a tilt alone, whose d1, at 0.33°, is over
  its bound of 0.08°; the same field against the prediction for lens 1's
  V6 terms read as `RadialOnly`, which lands on a1 too and whose b1
  comes at 0.01 of a1 for 0.76 predicted; a depth row with its d1 left
  out, and with d1 of the other sign, which come at 0 and at +0.134 of
  a0 for −0.134 predicted; and each field past the search, which leaves
  no term measured. Step 2's control is the yaw's field against the
  pitch's prediction (1.9 px). The bins' are the tracks swapped held to
  a bin predicted for each, and a track showing another scene, where 13
  of the 72 predicted bins aren't measured. `apart_deg`, which sizes a
  field past the search with no images, is held to 0 under the truth's
  model (1.2 × 10⁻¹³° at most) and to a planted roll of 0.5°.
- **3.4 on the images.** `error_budget_matches_the_images` holds each
  row of 3.4 that has a figure at 768² to the measured terms, within
  15 % or 0.2 px, with 3.4's two scales. A figure under 0.2 px, which a
  zero would fit as well, is held with its sign to 0.05 px of the figure
  worked for it, with a zero and the other sign failing. The helpers are
  `tests/common/budget.rs`, which the seam's own tests hold to the
  predicted fields.

**Measured** (a cloud container's 4 cores, debug build). The true stitch
against the ideal, more than 12° from the seam: `SeamLines` 32.50 dB and
0.9533 (at 1.5 m 32.54 and 0.9537; Kannala–Brandt 32.41 and 0.9519),
`Grid` 28.42 and 0.9271 (at 1.5 m 28.34 and 0.9255); a lens alone 26.2
to 26.4 dB on `SeamLines` and 27.7 to 28.0 on `Grid`. In the band the
stitch is 0.10 to 0.74 dB above the better lens, on all 20 views. With
nothing planted the strips lie 0.017 to 0.023 px rms apart, every term
under 0.002°, at a median NCC of 0.988 to 0.990. The 24 planted errors
come back 0.016 to 0.048 px off their predictions; the two largest are
the V6 terms read as {D5D6, D7 by axis}, 0.048, and the tracks swapped,
0.036 over their 44 bins. By 3.4's scales those two are 0.066 and
0.043 px, the other rows 0.021 to 0.039, and the true rigs'
misregistration 0.021 to 0.027 px (a probe's numbers: the test prints
the strip's): one row is over 0.05 px by the source's pixel, and rung
1's 0.1 px holds either way. The log gains come back as 0.3956, 0.3468
and 0.3561 for 0.3954, 0.3466 and 0.3466 planted; matched by them the
step is 0.18 LSB, and with the gains off 22.3 LSB. The common-mode
control scores 29.58 dB on `SeamLines` and 24.09 dB on `Grid`, with a
seam of 0.022 px. A lens alone's windows that reach past its coverage
held 4.9 % and 8.4 % of the SSIM's weight on the two lenses of
`SeamLines`, and with them the ideal blacked past the coverage scores
0.985 and 0.984 against the ideal, where the whole windows give 1; the
lens-alone SSIM floors rose by 0.022 on `Grid` and by 0.026 to 0.029 on
`SeamLines` when they were blessed again without those windows.

**What it costs.** The instrument binary takes 10.4 to 10.6 s of the
11 s it has of 19.6's 15 s (six runs; 10.1 to 10.4 s in the round's
earlier ones); the rig reference's tests take 1.6 to 1.7 s of their 2 s,
the seam's own 1.3 s of their 1.5 s and the crate's unit tests, the
metrics' among them, 0.2 s, so the slice takes about 13.6 s. Those
shares are for four free cores. The binary is bound by the CPU, at about
41 CPU-seconds, and it took 20.6 s on two cores and 40.5 s on one
(`taskset -c 0,1` and `-c 0`, a run each): on fewer cores, or beside
another build, it passes its 11 s with nothing changed. The budgets are
printed and not asserted (4.1 rule 5), and the binary has no share left
for a later slice to add to.

A pair of 768² takes 11 to 17 ms to make ready, by the machine's load
(the best of several, in three sets of runs). That is all but 0.1 ms of
an 18 × 1 strip afresh. Of a pair made ready Tier 1's strips take 33 to
36 ms and Tier 2's about 131 ms, where afresh they take 51 to 56 ms and
145 to 157 ms; `strip_coverage` takes 21 ms and 90 ms, and the 512 × 256
equirect 54 ms. At 3840² a lens a pair takes about half a second, 455 ms
at the best of three and 0.9 s in their mean, and its chains 470 MB. Of
it Tier 1's strips take 45 ms and Tier 2's 245 ms, where afresh they
take 537 ms and 750 ms: the chains were all but a tenth of a Tier 1 call
and two thirds of a Tier 2 one. `bin_shifts` and `signature` after them
take about 32 ms at Tier 1 and 280 to 340 ms at Tier 2, whatever the
lenses' size. (The review's probe, before the pair was split off and on
a loaded machine, had the calls afresh at 517, 549 and 751 ms at 3840².)

**The estimator's floors, and where each was set.** Two are 8.2's: a
sample above 0.95 on any channel is left out as clipped, and one below
0.01 is left out of the log ratio. Every other was set in this slice:
all but the last below on synthetic strips, without noise or with seeded
white noise on luma (independent on the two lenses and in proportion to
each sample's value). None has met footage.

- The noise floor of 3. The smoothing leaves white noise a texture of
  its own, 0.375 / (1 − ρ) times its mismatch for a best match that
  correlates by ρ. With the floor off, over 40 seeds of Tier 1's 72
  bins, a flat grey under 1 % to 4 % noise comes back valid in 1104 to
  1146 bins of 2880 at 0.38 to 0.92 times its mismatch, and a ramp
  across the band (0.35 to 0.65) in 2873 to 2876 at 0.23 to 0.95 times,
  with an NCC over 0.98; at Tier 2's 8 px a degree, 0.31 to 0.51 times.
  Another generator's 12 seeds reached 1.14 in one bin. So 3 is about
  three times what noise alone reaches and 2.6 times the most seen. What
  it costs is the faintest texture: waves a few pixels long, of a fifth
  of the mean, have at the least 190, 48, 22 and 5.7 times their
  mismatch under 1 %, 2 %, 3 % and 6 % noise at Tier 1 and 57, 15, 6.6
  and 1.9 times at Tier 2, where under 6 % noise some bins fall under
  the floor with shifts within 0.27 px; at a fiftieth of the contrast
  under 0.2 % noise they have 2.4 to 16 times, with shifts up to 0.5 px
  off, which is what a bin at the floor measures to. On the matrix's own
  strips a true model's bins have 12 times or more and a planted
  difference's 7 or more, but for one bin at 2.96, under the floor (the
  {D5D6, D7 by axis} row is fitted to 71 bins), and one at 3.6; another
  scene's have 0.05 to 0.3, and none of its 59 valid bins has
  information.
- The interior's three samples are the smoothing's reach, two for the
  blur and one for the spline. Texture over half the ring beside a sky
  of its mean, at rest under 1 % noise, over 40 seeds: without the rule
  the two sky bins beside the texture come back 0.2 to 0.6 px towards it
  with 0.85 to 1.5 times a textured bin's information, and put a term
  over 8.4's 0.02° on 20 seeds, 0.067° at the most; with it no seed is
  over, 0.015° at the most. Texture above the patches' rows, round the
  ring: without the rule an a0 of 0.035° to 0.062° under 0.5 % and 1 %
  noise; with it no bin has information. A ring of texture throughout
  loses bins to the rule only where the floor is already taking them.
- The others (a contrast of 0.2 %, a mean square gradient of 10⁻⁴ a
  sample, matches tied within 0.05 of NCC, a neighbour's shift within
  0.5°, peaks within 1.5 px as one match, a last step under a tenth of a
  strip pixel, half a patch's samples) were set on the synthetic strips
  of the seam's own tests (a pure shift, a step in the field, cells that
  repeat, a line a bin) and on the matrix's.
- The log gain's 16 samples. A channel's log gain is the median over
  the patch's samples that are 0.01 or more on both lenses, and it is
  NaN with fewer than 16 of them. No measurement is recorded for the 16,
  and no test is written for it.

A bin under the noise floor or the interior's is valid and without
information, as above; one short of the 16 samples on a channel lacks
that channel's log gain and nothing else, its shift and its information
kept; a bin under any of the others is invalid. What the tests hold of
the two rules is on a few seeds each: a flat or ramped sky under 1 % and
2 % noise leaves the terms within 0.010° where the floor off puts one
0.05° to 1.3° off; a scene against itself at rest under noise gives a
largest term of 0.015°; and a bin of noise carries no ring of repeating
cells to an alias on 40 seeds, where the floor off does on 5.

**Where the images didn't bear the plan out**, and what the tests hold
instead:

- **The band check's control.** Lens 1 turned 0.13° about +Y lowers the
  band's PSNR by 0.6 to 0.8 dB and leaves the stitch 0.2 to 0.4 dB under
  the better lens (on one seam of `Grid`, still above it), not the
  3.6 dB of 4.2's 1-D model: at the views' 0.35° a pixel a lens alone
  already scores about 25 dB on the 1° checker. The band check's control
  is lens 1 yawed 0.5°, on every scene and view where the yaw fails it:
  4.0 to 5.5 dB under the better lens on the side seams, and 2.0 to
  2.5 dB on `SeamLines`' poles, whose views hold 45° of the seam to
  either side of a pole that the turn itself leaves alone. On `Grid`'s
  poles the yaw leaves the stitch 0.1 to 1.3 dB under, which is
  recorded, and the control is the roll, 6.2 to 8.5 dB under. The 0.13°
  turn is held to lower the band's PSNR, and it fails the
  misregistration at 0.35 px.
- **No NCC collapse.** None of the gross controls brings the median NCC
  under 0.5 on these scenes. With the turn left out, the bins lock a
  period of `SeamLines`' checker away, at the search's edge, at 0.97;
  equidistant lenses on Mei's pictures give 0.97, and the Kannala–Brandt
  lenses read as equisolid 0.97. These three plant fields past the
  search, so the prediction holds no bin. They are told by the predicted
  size (the angle between what the two lenses show at one point of the
  seam: 90°, 5.1° and 18.2° in the mean), by a misregistration of 16.2,
  11.5 and 13.0 px, and by failing the ideal. The NCC check's own
  control is a track showing another scene: 59 of its 72 bins come back
  valid, at a median NCC of 0.085.
- **3 dB over the common-mode control** holds on `Grid` (4.32 dB for the
  stitch, 4.75 and 3.89 dB for the lenses alone) and not on `SeamLines`
  more than 12° from the seam (2.92 dB), where the 1° checker, which
  reaches 15° from the seam, sets the error at the equirect's 0.70° a
  pixel whatever the registration. The rule is there to show a slip that
  was in the stitch when it was blessed, so its own control is a stitch
  that slips already, against the control made from it, 0.5° further. On
  `Grid` one that slips 1° scores 1.11 dB over its control, and that is
  the control held; one that slips 0.5° scores 2.96 dB, under 3 by too
  little to rest a control on, and is recorded. So on `Grid` the rule
  sees a slip from about 0.5° on. On `SeamLines` it sees none: a stitch
  that slips 0.5° already scores 2.81 dB over its control, 0.11 dB from
  the true stitch's margin, and with the mask at 15° the two score 3.33
  and 3.98 dB, which 3 dB passes alike (a probe's numbers, which the
  test doesn't hold). `SeamLines`' margin is recorded in the manifest
  and not held, and its control is held to fail the floors.
- **The blue gain** comes back 1 % above the truth's, and the step is
  smaller under the measured gains (0.18 LSB) than under the truth's
  (0.54): at mid grey, +5 % red moves an 8-bit Cb by 0.3 of a code,
  which rounds away, so the coded picture's blue rises with its luma.
  The gains matched are the coded picture's, as they should be.
- **`Grid`'s score depends on the ideal's sampling.** The true stitch of
  `Grid` scores 31.1, 28.4 and 29.6 dB against ideals of 4², 8² and 16²
  samples a pixel, its lines lying along the equirect's rows and
  columns; `SeamLines` moves by 0.05 dB from 8² to 16². The tests use
  the goldens' 8². `Grid`'s floors hold the stitch to that ideal and say
  little of how good the stitch is.
- **3.4's figures.** Three rows are held to figures worked again, and
  each prints the table's beside them. Both yaws of the Euler class with
  the wrong sign measure 4.19 px, held to the 4.19 px that twice the two
  yaws' difference gives: the table's 2.3 px is one lens's, which the
  images hold too, at 2.29 px, and the pair's is a case the table lacks.
  The binding reversed in Tier 1's rig measures 13.9 px across, held to
  the 14.3 px worked from the angles' tilt and the swapped centres
  together (the table's "up to 9" is without the centres' part across),
  and 9.1 px along for 8.5 px worked, which the table doesn't have. V3
  against V6 measures an a0 of −0.145 px on lens 0 for −0.137 px worked
  from the seam circle's radius under the two models, and −0.101 px on
  lens 1 for −0.115, each held with its sign to 0.05 px; the table's
  0.15°, 0.57 px, is fx alone. Every other row with a figure at 768²
  holds within 15 % or 0.2 px.
- **Parallax along the seam.** 3.3 and 8.2 have parallax move the seam
  across itself alone. That holds for lenses whose centres lie on one
  line along the lens axis. `x5_like`'s lie 4.30 mm apart in the seam's
  plane (Pat's V3 t_x of −4.46 mm, less what lens 0's yaw brings in from
  t_z), so depth moves the seam along itself too, by that offset times
  q: a first harmonic on d1 at −0.134 of a0 at every depth, 0.164°
  (0.98 px by 3.4's scale along) for 1.5 m against infinity and 0.328°
  (1.97 px) with t_z's sign flipped. The matrix's two depth rows name d1
  with a0 and hold the ratio within 0.03, with d1 left out and d1 of the
  other sign as controls; held as a term the geometry doesn't couple, d1
  would have come within 1.6 points of the 15 %. 8.2 ranks the V6
  readings on the near clips by their fields along the seam because
  parallax has none; on a rig with a sideways offset it has this one,
  which the fit has to take from the candidate's own centres.

**Where the estimator differs from 8.2 as written.** A sample below 0.01
keeps its place in the shift, where normalising for gain and bias makes
a dark patch as good as a bright one, and is left out of the log ratio
alone; 8.2 leaves it out of both. `BinShift` is in degrees at either
tier: nothing converts Tier 2's shifts to source pixels, as 8.2 has them
reported, and what reports them does it by the source's own two scales.
`BinShift` has `contrast`, and `Signature` has `term_se_deg` and
`informed_bins`, which 8.2 doesn't list. 8.2's q for each 15° sector on
a near scene is the fit's (8.4) and isn't fitted here: depth that varies
with azimuth shows in what the fit leaves.

**For the shader** (M3.7, D66): what `fs_rig` and its tests take from
here that 10.3 to 10.5 and 13.4 don't say.

- The weights where no feather weighs a covered direction. Where both
  feathered weights are 0 the covering lens with the smaller θ takes the
  direction at a weight of 1, each takes ½ at one θ, and a lens that
  alone covers takes 1 (`Rig::weights`; D63's note of this date has the
  rule and its counts, 3304 of a 512 × 256 equirect's pixels under a
  feather of 0 at the default q). 6.2 and 10.3 have the feathers alone,
  and the WGSL copies the rule or differs from the reference on that
  ring. 10.5's `dfish_feather` control at h = 0 is such a tune.
- The mask's θ test is made in angle, or 10.3's cosine form is guarded
  (the bound 0 or more, and cos θ ≥ cos of it). Once the margin's angle
  passes θ_max the bound θ_max − margin · 2^λ / texels a radian is
  negative, the cosine is even, and the unguarded form covers directions
  `Rig::covers` refuses: on Pat's V3 lens 0 at 768² from LOD 7.25 to
  7.58, outputs a few pixels across, up to 108 of 401 directions within
  40° of the axis where the angle covers none (`render_rig`'s doc has
  the counts). M3.7's mask test needs a case at such an LOD. λ is
  clamped at 0 in the margin, as `Rig::covers`' doc says.
- A strip on the instrument's grid. 10.4 and 10.5 hold the GPU's strips
  to the CPU's and Measure seam (13.4) draws them, and today no view
  draws `StripSpec::dir`'s grid: an equirect view fills its target with
  the whole sphere and takes no framing, and a strip is no crop of an
  equirect at its scale (Tier 1's 61 rows are 16°/61 each with the
  middle row's centre on the seam, where an equirect 1372 wide has a
  boundary between rows). The shader needs an output whose pixel (i, j)
  looks along `StripSpec::dir(i + ½, j + ½)` in the rig frame, so that
  10.4's "the instrument's strips have the GPU's shape" can be held
  pixel for pixel.
- `Strip::valid` of a strip drawn so comes from
  `seam::strip_coverage(rig, spec)`: the mask at each sample's own
  footprint's LOD, which nothing else works out.
- 13.4's 1440 × 128 target is neither tier's size (1372 × 61 and
  2880 × 128), and no one `px_per_deg` makes it: it is 4 px a degree
  along and 8 across. `bin_shifts` reads a strip's own two scales and
  would take it; `strips`, `StripSpec::dir` and `strip_coverage` have
  one. Measure seam takes a tier's size, or a spec gains a second scale.
- A LOD map of a rig. 10.5's `dfish_lod_heatmap` holds debug mode 3
  against `reference::lod_map` for each lens, and `lod_map` is one
  frame's through an equirect placement: `RigDebug` has no LOD mode, and
  `lens_footprint` gives luma's footprint alone. The map for a lens
  (luma's and chroma's LOD as sampled, and luma's before clamping) is
  M3.7's to build.
- Rung 2 is rung 1's planes through the shader. Rung 1's camera, far
  tune, frames and views are `synth::rung`'s (M3.5), which
  `tests/instrument.rs` takes them from, and the boundary and
  `sphere_rig` are in the boundary crate (M3.5, F137): rung 3 and M3.7's
  rung 2 reach both, so there is one copy of each and every rung's
  camera is rung 1's. `Scene`, `Masks`, the stitches, the ideals and the
  attribution (`Plant`, `Lands`, `attribute_to`, `apart_deg`) stay
  private to `tests/instrument.rs` until M3.7 lifts what rung 2 needs,
  and M3.7 costs its own render of the pairs inside the 7 s that 19.6
  gives it. *Updated 2026-11-12 (M3.5):* this said M3.7 lifts the camera
  and the pairs into `tests/common` too; rung 3 needed them first. A
  first cut copied them into `synth::rung` beside `instrument.rs`'s own,
  with a test (`tests/rung_copy.rs`) that held the copy to its own
  literals rather than to `instrument.rs`'s; `instrument.rs` now takes
  them from `synth::rung`, with its 132 measurements and its manifest
  unchanged, and that test is gone. *Updated 2026-11-13 (M3.7):* M3.7
  lifted them, moved and not copied: `Scene`, `Masks`, the stitches, the
  ideals and the scores, with the near scene's rigs and the
  Kannala–Brandt camera, are in render's `tests/common/rung1.rs`, and
  the attribution in `tests/common/attribution.rs`, pub modules of
  `tests/common` beside `rig.rs`. `instrument.rs` takes them from there
  and keeps its tests, its blessing and what its tests alone use, with
  its numbers and its manifest unchanged; `synth::rung` still holds the
  camera, the far tune, the frames and the views. *Updated 2026-11-14
  (M3.7):* rung 2 renders its own pairs in the goldens binary, as above:
  its 5 tests take 4.99 s alone on the cloud's four cores, and M3.7's
  tests together add 7.73 s to the binary (17.54 s, against 9.81 s
  without them), past the 7 s that 19.6 gives M3.7 before its other
  suites (D66). The rest of this list is built as D66 says: the weights
  rule and the mask in angle in `fs_rig`, with a case where the margin
  passes θ_max (`fs_rig_tests_the_mask_in_angle`); the strip pass on
  `StripSpec::dir`'s grid with `strip_coverage`'s validity
  (`StillRenderer::strips`, held to `strips_of`); and a rig's LOD map
  (`reference::rig_lod_map`). 13.4's target size is still Measure seam's
  to settle (M3.13). *Updated 2026-11-14 (M3.7's last unit):* what this
  list left to M3.7 is built: the map for a lens is
  `reference::rig_lod_map`, debug mode 3 for a pair, which
  `rig_shader.rs` holds the GPU's map to, and rung 2 took what it needed
  of rung 1 from `tests/common` as the note of 2026-11-13 says. The
  times in the note above moved: at aef3e69 rung 2's module, nine tests
  with unit (e)'s, takes 5.57 to 5.64 s alone, and M3.7's tests take
  the goldens binary from 10.38 to 11.23 s to 18.27 to 19.69 s, about
  8.3 s; with the slice's tests outside the binary, about 10.5 s against
  19.6's 7 s (D32's and D66's notes, plan amendment 10).

**For the fit** (M3.6): what it must not take on trust.

- That a valid bin matched. `valid` says only that the bin found a match
  and settled on it. Where a lens shows another scene, or something
  moves or hides in the overlap, a bin comes back valid with a shift of
  several pixels at an NCC near 0, and where its texture is fine enough
  it has information too. The fit weighs each bin by its information and
  gates it on its own `ncc` as well, or shows that its Huber loss alone
  holds against such bins.
- That a bin's information is what its shift is worth. It leaves out the
  contrast and the noise's scale (above): the seam's tests measure
  0.0017 px rms at full contrast and 0.086 px at a fiftieth of it under
  the same 0.1 % noise, with the same information. 8.4's division by the
  weighted residuals' mean square sets one common factor, which bins of
  unlike contrast don't share. A bin that is part sky is the other case:
  with texture over a fifth of its columns it has 0.85 to 1.7 times the
  information of a bin textured throughout and measures up to three
  times worse, and neither rule above takes it.
- That a finite term is a measured one. By the normal equations, for
  bins informed alike both ways, a term's standard error is 0.12 to 0.17
  of one bin's noise over the whole ring of 72; at most 1.6 times it
  over two opposite sides of 12 bins each (8.6's usable take); 1.6 (a0)
  and 2.5 (b1) times over half the ring; over one 90° arc of 18 bins 47
  times for a0, 6 to 66 for a1 and b1 and 2.4 for c0; and over 30°
  11,000 times for a0, still finite. `valid_bins` and `informed_bins`
  don't tell these apart. The decisiveness rule reads `term_se_deg` or
  the fit's own covariance, never a count of bins or the absence of a
  NaN.
- That `term_se_deg` is the whole error. It covers the bins' noise as
  the fit's leftovers show it: a bias the bins share (a texture that
  aliases) doesn't show in it, depth that varies with azimuth widens it,
  and it takes each bin's information at its word.
- That the floors suit footage. They are synthetic (above), and Pat's
  clips are the first real pictures the estimator will see: bins of true
  texture under the floor, or bins of noise over it, are both possible.
- That a shift past the search shows. Such a bin comes back valid at
  whatever matches best inside ±3°, on a texture that repeats an alias
  with an NCC as high as a true match's. Only a prediction knows which
  bins those are.
- That parallax stays across the seam (above).

It makes a `LensPair` once for each pair of frames and calls `strips_of`
with each candidate. A pair of 3840² holds 470 MB, and 8.4's five frame
sets take ten frames between them, each frame a pair: held at once they
are 4.7 GB. `strips_of` deals its rows to `row_threads()` threads at
each call, so candidates tried from threads of the fit's own multiply
the two counts.

**Not held here.** 4.2's "no channel more than 0.1 off the CPU
reference" is rung 2's rule, the shader against these pictures (M3.7):
in rung 1 the pictures are the CPU reference's own. The band rule holds
a stitch to the better of its own two lenses, so it sees an error that
one lens has and the other hasn't, and none that both share: the near
pairs stitched at q = 0 pass it with the stitch 8.3 and 8.9 dB worse in
the band, and so does the common-mode control. The floors away from the
seam and the seam's own checks hold those errors, and nothing that reads
the band rule may take it for a check of them. `Grid`'s strips are never
measured, at either depth: the seam's checks and the matrix read
`SeamLines`' pairs alone, and `Grid` meets the estimator only as the
other scene of the NCC check's control. `Grid`'s frame code on the back
hemisphere isn't built: every picture is frame 0's and no check reads a
frame number, so M3.4 needed no code. The rows of 3.4 with no
figure at 768² (the scene at 10 m) and the two V6 readings the pair
isn't rendered under stay with the predictions. No LOD map of a rig is
built, and the estimator has met no footage: Tier 2's strips are held by
the seam's own tests on synthetic strips alone. The budgets are printed,
not asserted.

**Considered and not done.** A bin under the noise floor marked invalid:
a seam whose bins match nothing would then leave the median NCC to the
few bins that happen to pass, and 8.2's gross failure reads that median.
A control for the band rule out of an error both lenses share (the pair
at q = 0, the common-mode turn): the rule can't fail it. The lens-alone
SSIM over a lens's whole coverage, as it was first blessed: its windows
at the edge hold black against the ideal's scene, which is the mask's
edge and nothing of the stitch. The mean over the points of a patch that
lie inside the search, as the prediction for a bin part past it: the
estimator gives one shift for the whole patch, and for such a bin an
alias (bin 6 with the tracks swapped, 5.4 px from its mean). a0 alone on
the depth rows, and V3 against V6's a0 held to the budget's 0.2 px,
which a zero fits.

Also: a threshold of the test's own for `SeamLines`' margin over the
common-mode control (2.5 dB at first), which a stitch that slips 0.5°
already passes, at 2.81 dB; rendering the views whole (the band check
reads the stripe alone, and the whole binary would pass its 11 s); an
ideal of 4² samples for the equirect (`Grid` above); masking a
comparison by the bins the estimator held (a prediction decides which
bins count, so that an estimator that gives up can't pass); an NCC
collapse as the gross controls' attribution (above); a cache of a lens
picture's ray directions in synth, which would spare `Grid`'s and the
gained lens's pictures the lens's inverse, about half of what a picture
costs (it would be synth's change, at 54 MiB a lens).

Revisit if: the search widens or a scene without a repeating texture
joins rung 1, so that the gross controls can be attributed by the NCC; a
later slice needs time in the instrument binary, which has none to give;
the feather passes ±5°, so that the band leaves its 48 columns (the test
fails and says so); the ideal's sampling changes, which moves `Grid`'s
floors by a dB or more; footage shows a floor of the estimator wrong
either way; or M3.6's fit needs a term the eight don't hold.

*Updated 2026-11-28 (M3.6, the fit as built):* the fit that reads the
instrument is `render::seam::fit` (plan 8.4 to 8.6), with
`render::seam::predict`, the tests' `predict.rs` lifted into product
code fed from sphere; the tests keep their copy, through synth's
`lens::seen`, as the independent prediction. D64's note of this date
has what it found on Pat's clips and the row it wrote.

- **Stage G** (`fit::gross`) scores 4608 candidates (both bindings,
  both turn axes and the 1152 `EulerConv` values), of which the 2304
  that put block 0's lens within 5° of −Z are scored, by the band's NCC
  on the luma of each track's mip level nearest 480 px: 720 × 14
  directions, every half degree round the seam and to 3.25° across it,
  20,160 samples a frame, through `sphere::rig` directly. Those within
  0.8 of the best survive, and the gross rule is the best at 0.6 or
  more. Its plan of lookups holds 80 kB a candidate, about 185 MB for
  2304.
- **Stage F** (`fit::fine`) fits, on the frames at rest (`fit::rest`:
  lens 0's own strip turns under 0.02° to the next frame, and so does
  its standard error), the relative rotation, a common focal scale and
  the relative centre, with the depth as the clip's kind has it (a
  ground plane under a tripod, or each 15° sector's q profiled out in
  closed form within −1 to 3 m⁻¹), by Levenberg–Marquardt with a Huber
  loss whose corner is 0.5 px at 3840². It steps on predicted fields:
  the strips are unwrapped once under the leading candidate's rig, the
  Jacobian is n + 1 predicts held fixed, a step costs one predict, at
  most 12 steps, and where the fit has moved a bin's predicted shift by
  more than 0.1° (`REUNWRAP_DEG`; a predicted step is a fresh unwrap's
  within 0.042 px at 0.083° and within 0.25 px at 0.83°) the strips are
  unwrapped again under the moved rig, at most twice. A bin weighs its information over
  max(2(1 − NCC), 0.01), cut where it is part sky, and is left out
  under an NCC of 0.5, within 30° of the nadir and under the dark floor
  where one is set (none by default). A bin a candidate carries past
  the search counts as a residual as wide as the search.
- **σ** is the noise alone, with no χ² rescaling: a parameter's is the
  larger of its standard error, from each bin's scatter about its own
  mean over the frames, and its spread over five disjoint sets of the
  frames at rest, dealt in turn; a question's, of stage J's judged fit
  (for Q6, the best class's), is the largest of its residual's spread
  over the sets, the median over the bins of the standard error of the
  bin's mean residual (`se_px`), and 0.05 px at 3840², 8.4's "the
  larger of". A row's variance is its own along the directions its
  weight informs, so a bin of lines holds no error along them, and a
  bin whose every row is a line takes one degree of freedom from the
  scatter, two otherwise (the fix round's R2: the summed weight of
  lines that turn by hundredths of a degree put about 107 px along the
  seam on clip 8's error). Where no bin has a second frame the standard
  errors are NaN, null in JSON, and a fit dealt into one set settles
  nothing the rule judges.
- **Stage J** (`fit::judge`) holds the stored centres and sorts the
  survivors into classes: the candidates of one binding whose predicted
  relative rotations lie within 10° of each other (`GROSS_APART_DEG`)
  and agree, in each direction stage F determines, within max(0.05°,
  3σ) of stage J's centres-held fit along it, recorded as
  `Judge::tolerances_deg` (NaN about an undetermined direction, which a
  class isn't held to) and the loosest as `Judge::tolerance_deg`: 0.375°
  about Z on clip 10's first run and on clip 8's gate run, 0.590° on
  clip 10's gate run, and 0.05° where no direction is determined, as on
  clip 8's first. Survivors of one binding within 0.05° of each other
  are first merged into groups. A direction is undetermined where its
  σ exceeds the spacing of the classes' predictions along it, and both
  tilts are wherever q is free in each sector. It fits each class, the
  21 V6 readings, V3 against V6, both readings of the translation and
  the canvas maps as linear solves on the leader's strips, and asks
  8.6's questions. A class that ranks first without leading leads the
  next pass on its own strips; a reading told by condition 2's margin
  runs the pass again under it, at most three times; and passes whose
  best class fails condition 1 are followed once by a search over the
  classes and readings together.
- **The decisiveness rule** (`judge::conditions`): (1) the best at most
  3σ plus the parallax allowance; (2) the runner-up at least max(2 ×
  best, best + 5σ, best + 0.3 px); (3) the best wins on at least 4 of
  5 sets, of two or more; (4) the second scene settles the same answer,
  which `verdict` reads. The allowance (the review's F019,
  `judge::allowance`) is 0.18° in the open; 0 for a cover, and for a
  wall or a turn with no stated depths; and with depths, the median
  over the bins more than 30° from the nadir of half the greatest
  distance between any two shifts of the bin's 15° sector, under the
  clutter at its nearest and at its farthest, over 19 px a degree:
  0.1203° at clip 8's 1.5 m and 3 to 5 m. Each judged
  question records its allowance, and the report the depths.
- **The translation** (the review's F021): `Geometry.tz` is a
  `TranslationConv`, the stored t or the camera centre −Rᵀt. Stage J
  ranks the two as question Tz, and the verdict keeps `AsStored`, the
  physical prior, until Q4 is settled (`Rules::scale_settled`, which
  `rig-fit` passes false until M3.12 reads take 14).
- **A against C** (the review's F017): stage J solves each canvas
  map's sectors' q with the rotation held where the entry has it
  (`Fine::depths_by_canvas`), and `fit::suspect_scale(&[f64]) ->
  Option<Suspect>` calls a map's scale suspect where a q is below 0 or
  the farthest sector's above `SUSPECT_FAR_Q_PER_M`, 1 m⁻¹. It ranks
  nothing and moves nothing in the entry: Q4 is take 14's.
- **The report and the verdict.** `FitReport` (version 3 since the
  polish round's P1 and version 2 since the fix round's R3, 16 keys,
  each required, NaN as null) is data and JSON, and `fit::verdict(reports,
  &Rules) -> Entry` (version, geometry, stitchable, ruling, fired) is
  8.6's rules as one function, which always returns an entry: its
  geometry's evidence is a sentence for people, with no counts, and
  `ruling` the rules' full text (D64's note of 2026-11-29, P1). `rig-fit`
  (cli's binary behind the `fit` feature) runs a fit on a file and
  prints the report, the verdict and, with `--known-row`, the row for
  the table; past 8.9's flags it takes `--frames` as a comma list,
  `--second`, `--known-row`, `--tripod-height`, `--turns`, `--wall` and
  `--clutter`, and the hidden `--given`, and since the fix round
  `--note`, which `--known-row` needs (D64's note of 2026-11-29).
- **The matrix** (8.5): render's ignored `fit_matrix` test, which
  `cargo xtask fit-matrix` runs, in release by default as 8.5 writes it
  and in the dev profile with `--dev`, and `--only` narrows to a truth,
  a geometry or `push`: geometry 1's three cases with the check past
  the search, F019's wall, `binding-common` and F026's mirrored pair.
  The matrix builds stage G's plan once a calibration and shares it
  across the truths that read it (the review's F020: 10 plans built and
  43 reused). In the dev profile on the cloud's four cores the whole
  matrix's 28 rows took 1124 to 1246 s (1124 s at `0510bea`, after the
  fix round) and the push subset 130 to 150 s. 4.1 rule 6 runs the whole matrix on a slice that touches
  `render::seam`, `sphere::rig` or `synth::lens`, after its last change
  there, and the push subset on each push after; `cargo xtask props`
  (the review's F060) runs beside it the property tests of the crates a
  diff touches, and of the crates that link them, at 100,000 cases.

*Updated 2026-11-28 (M3.6, the fit's half):* what the fit does about
each thing "For the fit" says it must not take on trust, and what
Pat's clips 8 and 10 showed of it (`docs/research/m3/fit-clip8.md`,
`fit-clip10.md`). The estimator met footage here for the first time.

- *That a valid bin matched.* Stage F leaves out a bin whose NCC is
  under 0.5 (`FitOptions::ncc_gate`), whatever its information, and
  keeps the Huber loss as well, its corner at 0.5 px at 3840²
  (`fine::HUBER_PX`). On footage the gate has work to do: on clip 10
  the frames with 52 to 56 valid bins of 72 have a median NCC of 0.48 to
  0.67: only frame 450's (0.48) is under the gate, which leaves out more
  than half of its valid bins, and on the other five up to half match
  no better than 0.52 to 0.67. The frames with 27 to 31 valid bins have
  a median of 0.92 to 0.99.
- *That a bin's information is what its shift is worth.* A bin weighs
  its information over its mismatch, 2 (1 − NCC), floored at 0.01, cut
  where its texture covers part of its columns (`fine::part_sky`), and
  a dark floor leaves out a bin either of whose patches is darker than
  it (`a_bin_weighs_its_information_over_its_mismatch_and_its_sky`,
  `a_bin_under_the_dark_floor_is_left_out`). No common factor is
  trusted for the error: a parameter's σ is the larger of its standard
  error and its spread over five disjoint sets of frames. The runs on
  footage set no dark floor and counted no bin as part sky or dark.
  Under the porch of clip 8 some bins hold sky and indoors on clip 10
  some hold a window, and nothing told those from the rest; the spread
  over the sets is what carried them.
- *That a finite term is a measured one.* Nothing the fit decides reads
  a count of bins. Stage F gives each parameter's σ, and names the
  directions the clip leaves undetermined: both tilts wherever the
  depth is free in each sector, and any direction whose σ exceeds the
  spacing of the classes' predictions along it. Stage J sorts the
  candidates by the determined directions alone, and the decisiveness
  rule's three conditions read σ. Clip 8 is the case the bullet
  describes: on the first run 9 to 12 informed bins a frame (9 to 10 at
  rest), in arcs of five sectors on one side and three on the other,
  every term finite, the eight terms' standard errors 0.09° to 13° on
  the frames at rest (a0's 1.8° to 8.8°, c0's 0.21° to 1.07°, the two
  `fit-clip8.md` tabulates), and all three rotations undetermined (σ
  2.3°, 50° and 10.7°). Under the row its frames at
  rest give 14 to 16, and the roll is measured to 0.19° with the tilts
  open:
  the bins a clip has depend on the geometry its strips are unwrapped
  under. The report gives `informed_bins` and `term_se_deg` for each
  frame, for a reader.
- *That `term_se_deg` is the whole error.* It isn't on footage: a
  parameter's spread over the sets is 20 to 300 times its standard
  error on clip 8's first run (`fit-clip8.md`), and σ takes the larger.
  A question's σ is the largest of the sets' spread, the bins' standard
  error and 0.05 px, and on these clips either of the first two can
  set it: on the first run 0.318 px on clip 8, the radial-only fit's
  spread, with Q6's 0.155 px the bins' standard error (class 0's spread
  0.083 px), and 2.0 px on clip 10 (1.996 px; 2.289 px for Q6), the
  spread in both; on the gate's run 0.409 px on clip 8 (0.337 px for
  Q6), the bins' standard error in both (spreads 0.288 px and
  0.026 px), and 2.3 px on clip 10 (2.275 px; 1.629 px for Q6), the
  spread in both. No runner-up lies the 5 σ past the best that the
  margin asks, so nothing was decisive on either clip but the gross
  rule. Before the fix round (R2) σ took the along-seam error of bins
  of lines, which their residuals can't hold: 107.7 px on clip 8's
  gate run.
- *That the floors suit footage.* They were left as they are: the NCC
  gate at 0.5, the information floor as the instrument has it, the
  mismatch floor at 0.01, no dark floor. What footage shows against
  them: the planted file of `rig_fit_reports_a_planted_insv` gives 70
  to 71 valid bins a frame, as many informed, at a median NCC of 0.95,
  and term errors of 0.028° to 0.046° (c0's 0.028° to 0.032°), as the
  review measured it at `2657325`; that is taken under the table's row,
  which binds and reads otherwise than the file was planted, so it is
  no noise floor. Clips 8 and 10 give 23 to 59 valid and 3 to 17
  informed over the runs their notes give, with term errors from about a third of the
  planted file's (c0 on clip 10's frames 930 and 942, 0.011° and
  0.012°) to 280 to 460 times them at rest on clip 8's first run (b1 on
  frame 240, 12.9°), 870 to 1400 times at rest on the gate's run of
  clip 10 (a0 on frame 120, 39.8°), and 10,000 to 16,000 times on clip
  8's turning frame 30 (a1, 452°). Whether so few bins pass because a porch and a room hold
  little texture at the seam, or because the information floor is too
  high for coded footage, two stand-in clips can't say, and no floor
  was moved to find out: take 14, outdoors with texture all round, is
  the first clip that can.
- *That a shift past the search shows.* The fit steps on the field each
  candidate predicts (`seam::predict`), so it knows which bins a
  candidate carries past the search. Such a row has no residual; it
  counts in the cost as a residual as long as the search, over the
  degrees of freedom it would inform (`Fit::past`). Left out, a
  candidate nothing fits ended on the few bins it could fit exactly and
  ranked first for it.
- *That parallax stays across the seam.* A row's residual has two
  parts, across the seam and along it, weighed by the bin's own
  information matrix, and each sector's depth moves its bins along the
  direction the prediction gives for that bin, not across by
  assumption. Each report gives a residual with its part along the
  seam (clip 10 under the row's reading: 1.90 px, 1.26 px of it along).

`rig-fit` keeps the decoded planes of every frame it was given, each
with its next frame on one track, and the fit makes a `LensPair` of one
frame at a time: ten frames of 3840² peak at 2037 to 2055 MiB resident
on clips 8 and 10 (2.14 to 2.15 GB), under the 4.7 GB the paragraph above
reckoned for ten pairs held ready at once. A fit of ten frames takes
126 s on clip 8 and 181 s on clip 10 from the placeholder, and 130.5 s
and 176.5 s from the row, in the dev profile on the cloud's four cores,
decode included, at `0510bea` (`docs/perf.md`).

*Updated 2026-11-29 (M3.6's fix round, R2, R4, R5 and R24):* four of
the fit's numbers now are what 8.4 names them.

- R2, σ. A bin's standard error took the inverse of its rows' summed
  weight. A row of a line has none along the line, but a bin's lines
  turn by hundredths of a degree from frame to frame, their sum then
  missed `is_line`'s test, and the inverse of what the turning leaves
  along them put hundreds of pixels on the bin's error: σ was 107.7 px
  on clip 8's gate run (107.7 px along, 0.44 px across) against a
  spread over the sets of 0.03 to 0.29 px, so condition 2 could never
  pass on footage and condition 1 never fail. Each row's variance is
  now its own along the directions its weight informs, and σ is the
  largest of the sets' spread, the bins' standard error and 0.05 px
  (above, and `a_bin_of_lines_has_the_error_its_lines_give`). No
  verdict on clips 8 and 10 moved.
- R4, the gain. It was ln of block 1's lens over block 0's under the
  binding of the group stage J ranked best, which the report doesn't
  record, so its sign followed the ranking: on clip 10 R was −0.0121
  under a reversed group and +0.0147 under a direct one. It is now ln
  of track 1's lens over track 0's, whichever binding the strips were
  unwrapped under, and the two read +0.0121 and +0.0147.
- R5, stage J's tolerance, is per direction (above). It was one
  number, the loosest over the determined directions, both for forming
  classes and for whether the fit is predicted: latent on clips 8 and
  10, where the roll alone is determined, and on a take that
  determines more it would hold every direction to the loosest.
- R24, the ground. Stage J held the leader's height while it judged
  tilts that trade against it; every judging fit now frees the height
  where stage F freed it.

*Updated 2026-12-01 by D70 (M3.13):* "13.4's target size is still
Measure seam's to settle (M3.13)" is settled: Measure seam takes a
tier's size, chosen by `seam::tier_for` from the source's scale across
the seam (Tier 2 where both lenses reach its 8 px/°, else Tier 1), and
no spec gains a second scale. The reading, `seam::read` of
`bin_shifts` under the rig the strips were drawn by, with its dominant
term and its hint (`seam::reading`), is the one function the tests
(`crates/render/tests/fine_tune.rs`), the window's Measure seam and
agents' `look` in mode seam call.

*Updated 2026-12-02 (M3.13's fix round, T2):* the misregistration, 13.4's
"px rms" (`Reading.misregistration_px`) and the tests' own
(`Seam.misregistration_px` in `tests/common/attribution.rs`), is the rms
of the shifts over the bins with information (`BinShift::informed`),
the bins the terms are fitted to, not over the valid bins as M3.13's
design and brief had it after `Seam::of`. Plan amendment 5's three
states let a valid bin with no information count only in `valid_bins`,
`median_ncc` and `log_gain`: its shift is wherever its noise matched in
the ±3° search. On clip 8 at 5 s the line read "49.8 px rms" over 34
valid bins, 36.8 px over the 14 with information and 57.1 over the 20
without; rung 1's true strips with a flat, noisy quarter read 3.87 px
over 64 valid bins and 0.03 px over the 54 with information
(`misregistration_reads_only_informed_bins`). Where fewer bins have
information than matched, the line says so ("36.8 px rms on 14 of 34
bins; …"), and with none it says "misregistration not measured". The
attribution's gross controls move a little where they leave bins
without information: the turn left out 16.1697 px to 16.1693,
Kannala–Brandt lenses read as equisolid 12.9735 to 12.9697 and
equidistant lenses 11.4953 to 11.4444, so the "16.2, 11.5 and 13.0 px"
above is now 16.2, 11.4 and 13.0; the V6 camera under 6.1's D7
reading 5.1642 to 5.1971, the dfish goldens' V6 reading control 5.4916
to 5.6285 and V6 as rendered 0.0475 to 0.0476; the track showing
another scene has no bin with information and no misregistration (it
read 6.5054). The true rigs' numbers don't move. `instrument.json` and
the dfish seam manifest, which a bless alone compares, still hold the
old figures until the next bless.

*Updated 2026-12-02 (M3.13's fix round, the terms' standard errors):*
the reading names a term only where it stands at least twice its
standard error (`Signature.term_se_deg`) from zero (`seam::reading`'s
`CLEAR_SE` and `stands_clear`). `dominant` takes the largest such term,
the rest where that is larger, from 0.03° as before; the line writes
roll, scale or distance and tilt only where they stand clear, the tilt
that of the ones of a1 and b1 that do, and says "no term stands clear
of the noise" where none does, or "roll, scale or distance and tilt
within the noise" where only another term does. On clip 8 the line had
named terms within their errors: at 0.97 s, on 10 informed bins of 52,
"roll -22.92°, scale or distance -279.13°, tilt 324.88°", every term
within 1.2 errors of zero and a1 named at 0.53, which now reads "5.7 px
rms on 10 of 52 bins; no term stands clear of the noise"; at 15.98 s
the largest term, a0 at -2.56°, stood 0.90 of its error from zero and
was named, where a1 (2.85 errors) now is, and the line reads "roll
-0.63°, tilt 1.48°". The factor is clip 8's: read at 8 times from 0.97
s to 28.0 s, the terms never twice clear (a2, c1) spread from −1.54 to
+1.85 errors, each term twice clear at some time kept its sign wherever
it stood one error clear, and the terms' scatter over the times was
0.57 to 1.48 of their errors. On render's `Plant::Roll` pair (768² a
lens), whose errors are 0.0004° to 0.0007°, a0's 0.0018° of bias stands
clear and a1 and b1 don't, so the planted roll reads "3.0 px rms; roll
+0.50°, scale or distance +0.00°" and the truth "0.0 px rms; scale or
distance +0.00°". The window's fixture in
`fine_tune_end_to_end_on_one_fixture` is another seam: there a tilt
that rounds to 0.00° stands clear too, and the rolled lens reads "3.0 px
rms; roll +0.50°, scale or distance +0.00°, tilt 0.00°; photometric
step -0.2 EV", the step its stored gain of 0.9 on lens B.
The attribution matrix and the dual-fisheye goldens, which name terms
through `dominant`, print and hold the same as before.

*Updated 2026-12-03 by D72 (M3.15):* "No measurement is recorded for
the 16, and no test is written for it" (above) is stale: M3.6's
`the_log_gain_holds_at_its_sample_minimum`
(`crates/render/tests/fit/engine.rs:3501`) holds 15 samples reporting
none and 16, 32 and 64 within a median's error, with no gain as its
control. M3.15 writes no new test for it (amendment 5's 16 samples). The
exposure match's own minimum, 200 samples a channel, is render's
`seam::gain::MIN_SAMPLES` (D72).
The dfish seam manifest now holds the figures M3.13's fix round
moved (above): M3.15's fix round blessed `dfish_seam` with its
exposure arm (07ac356), and the V6 reading control went 5.4916 to
5.6285, V6 as rendered 0.0475 to 0.0476 and the turn left out 16.1697
to 16.1693 on both rect seams, each on the same side of its 0.1 px
bound as before (the two controls over it, V6 as rendered under it);
every entry's `driver_info` went from Mesa
25.2.8-0ubuntu0.24.04.4 to 24.04.5, the box's Mesa update. No bound
moved. That blessing touched the dfish seam manifest alone.

## D66. Stitching in the projection pass: an entry point per source kind, the rig in its own bind group, no intermediate equirect

*2026-11-14, M3 slice M3.7. The M3 plan, `docs/design/m3-plan.md`
sections 10.1 to 10.5 and D66 in its section 23, has the detail;
amendment 5 corrected 10.3 before the slice began. This is the stitch
as its five units built it. Updates D31 and D32.*

What:

- **Entry points, not an override.** `shaders/rig.wgsl`, appended to
  `project.wgsl` in one module (`layouts::PROJECT_WGSL`), adds `fs_rig`,
  a lens pair through the view, and `fs_rig_strip`, one lens unwrapped
  about the seam on `StripSpec::dir`'s grid (`ViewUniform::strip`,
  `out_kind` 2), beside `fs_project` and `fs_flat`. The projector's
  pipelines are keyed by filter, debug mode, pass (`Project`, `Flat`,
  `Strip`) and source kind (`SourceKind::Equirect` or `Rig`); `prepare_rig`
  and `prepare_strip` build a pair's ahead of a draw, and
  `Projector::pipeline` builds outside its map's lock, so threads
  preparing different pipelines build them side by side. `SourceRef`
  says what a draw reads: one equirect slot, or two slots by track with
  the packed rig, which `record` refuses where it was packed for slots
  of other sizes than those bound (the M3.7 review's N1 and N3).
  `fs_eac` (M3.18) and `fs_project_caps` (M3.20) aren't built.
- **Bind groups.** Group 0 is the view at binding 0 and, for a pair, the
  rig at binding 1 (`layouts::view_rig`), a bind group each
  `LinearTarget` holds as `rig_group` beside `view_group`. Group 1 is
  block 0's slot, as an equirect's slot is bound. Group 2 is the sampler
  with the caps uniform and the cap texture (`layouts::sampler_caps`):
  until M3.20 the projector's four `caps_off` groups, one for each of
  the sampler's wrap and filter, with the caps off and a 1×1
  transparent cap. Group 3 is block 1's slot. `fs_project`'s layout
  and bind groups are unchanged, and so are the 24 old golden rows'
  PNGs and manifest.
- **The uniform.** `render::rig::pack(rig, slots, gains)` is the one
  place a `Rig`'s f64 numbers become the shader's f32: `RigUniform`, 416
  bytes, two `LensUniform`s by calibration block (`lens_from_rig`'s rows,
  `centre_m` with θ_max, Mei's or Kannala–Brandt's numbers with the
  base, texels a radian at θ_max and in the band, θ_frame, the rig's
  side, which the frame term reads (never the slot's), the band's centre
  c_b, the slot's luma size and the frame's gain), then q, h, the margin
  at LOD 0, the model and each block's track, which only the draw reads,
  to bind the slots. It refuses a Mei lens beside a Kannala–Brandt one
  (one model a rig; such a rig renders on the CPU alone, and no file's
  calibration makes one), a gain that isn't finite and 0 or more, and
  blocks that don't read tracks 0 and 1, one each, as `render_rig` does.
- **`fs_rig` copies `reference::render_rig` as built.** For each lens:
  the ray through the parallax at the stitch distance, `normalize(d −
  q (c_b − o))`; the model's projection (`Unified::images`, and
  `KbLens::project` by atan2, never acos); the footprint from the
  pixel's five rays (`Footprint::of`); the mask tested in angle, θ ≤
  θ_max − margin(λ) / texels a radian, with margin(λ) = margin_texels ·
  2^λ and λ clamped at 0, and the frame term against the rig's side;
  the taps as `fs_project` takes them; the lens's gain in linear light.
  Then the weights, F025's feather about each band's centre c_b with h_b
  shrunk where the mask leaves less room (D64's note of this date), h ≤
  0 a step; where no feather weighs a covered direction, the covering
  lens nearer its band's centre takes it whole, ½ each at a tie; and the
  blend before the f16 store. θ takes one Newton step on the driver's
  atan2, whose polynomial on lavapipe misses by up to 3e-6 rad where
  the weights need f32's own precision. A fisheye view past θ = π is
  black. Debug modes 1 to 7 are 10.3's and `render_rig`'s: 4 and 5 a
  block alone (in the strip pass, the strip's block), 6 the weights, 7
  the seam difference × 8 with the frame's gains, and 3 the LOD of the
  lens that weighs more (`reference::rig_lod_map`, black where no lens
  covers).
- **`StillRenderer`'s pair.** `render_blurred` and `render_yuv` take
  `SourceFrames`: `One(LensFrame)`, or `Pair { lenses, rig, gains }`
  with each lens's frame and where its planes are (`PlaneSource::Bytes`,
  `Imported` or `Buffer`). A pair is packed before any upload; each lens
  goes whole into its track's slot by its own path, a slot reused when
  it fits; the blur loop averages the views in linear light, as for one
  frame. `render`, `render_imported` and `render_copied` stay one-frame
  wrappers. `StillRenderer::strips` draws both blocks' strips through
  the strip pass, with `seam::strip_coverage`'s validity. `slots()`,
  doc-hidden, gives both slots by track for the Tier 2 check of a
  pair's slots.
- **The CLI and agents.** `agent::still`'s `Still::open_pair` takes a GPU
  and the caller's decoder, render node and zero copy, as `Still::open`
  does: both lenses on one shared FFmpeg device under path B, two
  imports held until the render is done under `--zero-copy`, the bytes
  otherwise; `StillPair::render` stitches through `render_blurred` with
  the lenses by track and unit gains, and with no GPU on the CPU
  reference as before. `spherecut frame` on an Insta360 pair whose
  calibration reads stitches on the run's GPU unless `--reference`
  (renderer `gpu`, the adapter named); `--decoder vaapi|vulkan` decodes
  each lens as on any file, under `--reference` too, and a decoder that
  isn't there is `hw_unavailable`, exit 3. The weights and the seam
  difference are read back linear and coded with no OETF, as the CPU
  reference writes them. `look` at such a file draws the GPU's stitch in
  view, sphere, cube and sheet, both lenses decoded by the copy path, as
  look decodes any file (it has no zero copy); a stitched equirect tile
  under 160 px wide is rendered a whole number of times larger, at 160
  or more, and scaled down by area (`image::shrink`), amendment 5's
  first choice: the margin grows with λ, so an equirect coarser than
  about 2.5° a pixel has a gap at the seam that no lens covers (2.7 % of
  the X5-like rig's picture at 128 px wide, none from 160). A pair
  without a calibration is shown as its lenses with `no_calibration`.
  The hints follow (`INSTA360_PAIR`, `INSTA360_NO_CALIBRATION`;
  `INSTA360_UNSTITCHED` is gone), and `not_yet`'s advice for a camera's
  project drops `--reference`.

Departures from the plan's row:

- The band's centre (F025). 10.3 and 6.2 centred each lens's feather on
  90°, but at q > 0 a lens, its centre at p_b, sees the seam's plane
  δ_b = atan(q p_b·a_b) further out (0.46° on the X5's baseline at 0.5
  m⁻¹, 3.06° at 3.34), so the band both lenses weighed was 2(h − δ)
  wide: 3.89° of a 10° band on x5_like at 3.34 m⁻¹. It is now centred at
  c_b = 90° + δ_b, with h_b = min(h, max(room_b, 0.5°)), room_b =
  min(θ_max, θ_frame) less the margin's angle less c_b, and the same rig
  gives a band of 10.052° on average. The row's "at most min(θ_max,
  θ_frame) − 90°" is that room, from c_b instead of 90°.
- `fs_eac` and `fs_project_caps` wait for M3.18 and M3.20; group 2's
  layout and its caps-off groups are built now, so an equirect with caps
  later changes no layout.
- The media's own four caps groups wait for M3.20 with the caps; every
  draw takes the projector's caps-off groups.

Why: PROMPT.md:65 asks for a stitch in the projection, and one pass reads
each lens once at the footprint the view needs. An 8K RGBA16F
intermediate equirect is 225 MiB a frame and filters the picture twice.
wgpu-core 30.0.1 builds an entry point's interface before overrides
exist (10.1), so an override would make every equirect pipeline bind the
rig; `fs_project_holds_no_rig_global` holds that it doesn't. A bind
group fits only pipelines whose layout matches it, and a cap belongs to
the media, not to the targets that draw it. The X5's square frame cuts
its image circle at 99° to 103° on Pat's numbers [C], inside the reach
of a wide feather, hence the frame term and h_b. q is stored, linear in
disparity with 0 for ∞, and metres are shown. Gains apply in linear
light, where the lenses' exposures differ by a factor.

Tested (Tier 1 on lavapipe; every check with a control that must fail):

- `tests/pipelines.rs`: every pipeline builds, each uniform matches its
  WGSL struct offset by offset (control: `Rig` at 400 bytes for 416),
  and `fs_project_holds_no_rig_global` by naga's analysis.
- `tests/rig_shader.rs`, 15 tests against `render_rig_of` by D32's
  reference rule: the stitch, modes 4 to 7, the ring no feather weighs,
  the mirror pair's tie, the mask in angle at an LOD where the margin
  passes θ_max (control: the unguarded cosine form), level 0, a lens
  with no image, blur in linear light, `render_yuv`, the refusals of
  `render_from` and `pack`, a side unlike its slot, a rig packed for
  other slots than those bound (`record` refuses it), the GPU's strips
  against `strips_of`, and `rig_lod_map` against mode 3. It takes 0.72
  to 0.80 s by its own clock at aef3e69, against a 0.8 s share it prints
  and doesn't assert.
- `tests/upload.rs`: `a_pair_renders_alike_on_every_upload_path`, bytes,
  buffers, imports and each mixed pair bit for bit (control: the
  buffers swapped between tracks, 23418 of 24576 values differ).
- `tests/reference_rig.rs` holds the stitch apart from 7a06482's weights
  about 90° (116 pixels, 909 f16 steps, in the ring's step case).
- The goldens binary: `dfish_seam`'s 8 rows and `dfish_views`' 9 (plan
  10.5) with their controls, measured and held each run, three runs
  identical; and rung 2's 5 tests, rung 1's shots drawn by
  `StillRenderer` from rung 1's pairs against rung 1's pictures, floors
  in `goldens/rung2.json` (D32's note of this date). The 24 old rows
  pass against their untouched PNGs and manifest. "Identical" is held,
  not only measured (the M3.7 review's N6): each dfish row's entry
  records `pictures_fnv64`, an FNV-64 of every picture the row drew of
  a pair and every GPU strip it read, its controls' among them, and a
  run on the driver build that blessed it (adapter and driver info),
  from the same source, fails if the hash moved; on another driver, or
  in Tier 2's modes, the row's thresholds alone hold it, as before. A
  stored pair row keeps only the picture of the rig its recorded
  calibration and geometry build (N8), and `dfish_hifreq_tinyplanet` is
  held to the CPU reference over its whole picture as well as to the
  ideal over its minified disc (N5). The poles' rows, `dfish_zenith` and
  `dfish_nadir`, hold the far `Grid` pair's picture to its twin's (the
  rig turned 180° about +Y with its blocks swapped) within 2/255 at
  every pixel. Their control fails by geometry on any driver: it is the
  twin with each block keeping the track it read in the camera, as a
  stitch that bound each block to the slot of its own index would draw
  it, and it put 65 411 and 65 311 of the 65 536 pixels past 2/255 on
  lavapipe, most by more than 32 LSB, where D32's other-driver rule
  lets a driver move each picture by 8 LSB at most. 10.5's implicit-LOD
  control is measured there and not held: a fisheye's uv has no wrap
  for a quad's derivatives to cross, and on odin's RX 7600 under RADV
  (1a7a64e) it put no pixel past 2/255.
- agent's `rung3_gpu_render_equals_rung2`: the rung 3 file through
  `open_pair` on lavapipe equals rung 2's render of synth's planes byte
  for byte (control: the stored reversed binding).
- cli's `frame_insv_stitches_on_the_gpu` and agent's
  `look_stitches_an_insv` and `look_shows_an_uncalibrated_insv_as_lenses`.
- Tier 2h, for odin: the goldens' Tier 2 tests run the `dfish_*` lists
  too (on a GPU, RADV among them, against each row's CPU and ideal
  references and its controls, never lavapipe's stored PNGs; on the
  host's llvmpipe against those PNGs by the other-driver rule),
  `rung2_on_radv` (rung 2 on the GPU against lavapipe's pictures by the
  other-driver rule and against rung 1 by the reference rule), and
  `zero_copy_pair_frame_matches_the_copy` and its Vulkan twin, an
  `.insv`'s `frame --zero-copy` under VA-API (DMA-BUF) and path B
  against a software decode, strict, with each lens's slot read back and
  labelled against odin's GFX11 R8 signature (D77) where a slot holds
  other bytes than its frame's. On the seam difference, which rung 2
  holds in the lenses' linear light, `rung2_on_radv` scales the
  other-driver rule's two LSB thresholds by what a driver's steps in
  each lens's display values come to there: each block's largest gain
  times the sRGB EOTF's slope at 1 (2.4/1.055), summed, and one f16
  step more, which makes 18.32 and 36.52 LSB at unit gains. That takes
  D32's steps as how far each lens's display value itself may move,
  leaving out its 8-bit rounding (with it, 22.87 and 41.07 LSB), and the
  count, the PSNR and the SSIM stay, so the rule errs strict in three
  places and is wider than its arithmetic in none. Odin's RX 7600 under
  RADV at 1a7a64e had put 6 and 7 pixels of the equirect's and the −X
  stripe's seam difference past D32's 4 LSB, at most 6 and 5, and failed
  on the count alone. Most of that distance was lavapipe's own: against
  rung 1, the RX 7600's seam difference on the −X stripe measured 71.74
  dB with no channel more than 0.0016 off, and lavapipe's 51.52 dB with
  a channel 0.0172 off; on the equirect, 80.45 dB against lavapipe's
  60.71 dB. On each GPU the seam difference's control is lens 1's
  centre moved 2 px (4.2's plant), which must fail the scaled rule by
  each clause the scaling widened. It does so on every driver the rule
  admits by construction: such a driver draws it within the rule of
  lavapipe's drawing, and on lavapipe 1677 of its pixels are more than
  twice 18.32 LSB off, where it takes more than 8, and 14 more than
  twice 36.52, where it takes one. The test checks that on its own
  lavapipe before any GPU. Lens 1's centre moved 1 px fails the scaled
  rule on lavapipe in Tier 1 (2202 pixels past 18.32 LSB, 61.66 LSB at
  most) but has no pixel more than 73.04 LSB off, so a driver the rule
  admits could pass it on the most: it is that check's control, not the
  GPU's. Each failure names its picture's worst pixels.

P-SHADE, the pass's cost on odin (≤ 0.8 ms at 1080p, ≤ 2.0 ms at 4K;
`bench_stitch_pass`), passed on odin's RX 7600 under RADV at 1a7a64e (PR
#40, `hw-reports/m37-1a7a64e/`): the stitch took 0.49 ms at 1080p and
1.90 and 1.88 ms at 4K, the medians of three in each of two runs (0.48
to 0.50 ms and 1.84 to 1.94 ms across their samples), against amendment
6's `fs_project` baseline of 0.22 and 0.77 ms (`bench_upload_5k7`'s
project rows; the same runs' projection on the stitch's views read 0.20
to 0.21 and 0.76 to 0.77 ms), so 0.10 to 0.12 ms to spare at 4K and
neither redirect needed. On a miss the redirect would have been an
analytic Jacobian for the LOD in place of the five rays, then a cheaper
mask. The same run passed the zero-copy pair tests at 0 LSB on both
views (the reversed binding 92 LSB off, no slot mismatch) and
`goldens_on_host_llvmpipe`, and failed the two checks unit (e) then
changed in the tests, the poles' implicit-LOD control and the seam
difference's count (above). odin's rerun of the three goldens tests at
aef3e69 (PR #41) passed all three twice, every line the same, and is
recorded in PROGRESS's M3.7 note.

Cost, against 19.6's M3.7 line (what it adds to the goldens binary, rung
1's pairs rendered afresh included, at most 7 s), on the cloud's four
cores in the debug build at aef3e69: the goldens binary takes 18.27 to
19.69 s (18.95 s on average over six runs), and 10.38 to 11.23 s (10.65
s) with M3.7's tests left out, so about 8.3 s more. The three dfish
modules are about 7.8 s of that (the binary takes 10.90 to 11.47 s
without them, 11.19 s on average), and the slice's five harness tests
about 0.5 s (0.70 to 0.72 s alone). Outside the binary, by each test's
own cost, or its binary's growth where the test shares one:
`rig_shader.rs` about 0.8 s (0.72 to 0.80 s by its clock), `upload.rs`'s
pair test and bench smoke 0.16 s, `rung3_gpu_render_equals_rung2` about
0.17 s of `rung3.rs`'s 2.20 to 2.25 s (its `BUDGET_S` raised from 2.0 to
2.3), `frame_insv.rs`'s GPU tests about 0.31 s, `look`'s three `.insv`
tests about 0.56 s, and `tier2_frame.rs`'s two lavapipe checks 0.21 to
0.23 s; `pipelines.rs` and `reference_rig.rs` changed tests rather than
adding binaries. So M3.7 adds about 10.0 s with the modules alone
counted in the binary and about 10.5 s with its harness tests, past its
7 s by 3.0 to 3.5 s. Unit (d) had counted 9.66 s at 93dc284, without
`frame_insv.rs`'s GPU tests and against the binary's older 9.81 s base.
Pat's card on the row recommends raising it to 10 s; until Pat answers,
the plan keeps 7 s with the overrun named (plan amendment 10). No
fixture was shrunk and no check cut.

Considered and not done: an override constant for the stitch, and an
intermediate equirect (both above); capping the margin for `look`'s
small equirect tiles, amendment 5's other choice, which would change the
mask from the one every test holds the stitch to.

Revisit if: P-SHADE misses on odin or another GPU, its 4K margin of
0.10 to 0.12 ms being small (the analytic Jacobian, then the mask);
Pat's card on 19.6's M3.7 row is answered with a cut rather than a
raise; a camera pairs unlike models, which would need a model a lens; a
driver's atan2 misses by more than one Newton step takes back; or
M3.20's caps want more than group 2 holds.

## D67. Frame-locked pairs: a camera's two lenses show only as pairs of one clip time

*2026-11-11, M3 slice M3.8. The M3 plan, `docs/design/m3-plan.md`
section 9 and D67 in its section 23, has the detail; this is the lock
as its four units built it and the review round left it. Updates D34
and D40.*

What:

- **The open.** `Player::open_locked(path, [s0, s1], LockSpec)` opens
  two video streams of a file as a lock group, player streams 0 and 1,
  beside `open_streams`. The open worker reads both tracks' timing
  through `MediaBackend::track_timing` before it chooses decoders,
  whatever the preference. The trait method has no default body, so
  every backend answers it and every wrapper passes it on.
  `FfmpegBackend` answers from P-TRK's `media::mp4::track_timing` for
  an MP4 or MOV track, and `None` for any other container and for a
  fragmented MP4.
  - The worker that opens second compares the lenses under the status
    lock, in this order: tables at all (`"timing"`), time base, start
    (after `LockSpec.offset`, 0 for the X5: a known offset between the
    lenses' first frames, taken off the second lens's start before the
    compare), constant rate, size, and `stts` and `stss` over the common
    prefix. The first field that differs refuses the group, said once
    (`PlayerEvent::LockRefused {field}`, the names in
    `playback::lock::field`).
  - The frame count is not compared. Once locked, a lens with fewer
    frames is said once (`LensShort {stream, frames}`) and ends the
    pair. The slot floor is checked before `LensShort` is said.
  - Nothing of the pair shows while the group is pending. Refused,
    the lenses show as `open_streams` shows them.
  - The snapshot's `lock` (`LockSnapshot`) gives the status
    (`Pending`, `Locked` or `Refused {field}`), the group base and the
    group's `until`. A close lets go of the pair and the group under the
    status lock.
- **A member that fails.** The rule turns on whether the member has
  handed out a frame of the open, not on whether the group is pending
  or locked.
  - A member that can't open, or fails before it has handed out a
    frame, refuses the group with `"open"`, pending or locked. Under the
    same status lock the group's `until` and the cache's group are let
    go, and the other lens plays on alone. Locked, a member whose first
    frame failed had nothing to pair with, and the pair would have stood
    still for good.
  - A member that fails once it has handed out a frame, after any
    fallback (`DecodeFailed`), ends the pair at its last frame, pending
    or locked: its end is set for the presenter's check of the end, as a
    shorter lens's is. A frame decoded past it (a seek past damage) puts
    back what was there.
  - A seek or a step at or past that end counts the failed member as
    landed on its last frame, so the pair lands there.
- **The present.** `lock::pick_pair` takes the largest clip time at
  or before the clock's at which both members have a Ready or Shown
  slot of the open's epoch at exactly that time. Of a member's two
  slots at that time, it takes the Shown one, else the higher place in
  its run, else the lower slot.
  - `show_pair_over` shows both slots or neither, and gives the first
    back when the second can't go up. A pair that can't go up leaves
    the pair on screen up.
  - A seek's landings show together before the clock is set to them,
    and an instant step's frames show only at one time.
  - The branch that shows each stream's frame as it arrives stays, for
    unlocked streams and refused groups.
- **Drops and skips.** The frames passed over between two shown while
  the clock runs are skipped up to the presents' cadence and dropped
  beyond it (`Counter::Skipped`, `"skipped"`, beside
  `Counter::Dropped`), for every player.
  - The cadence is one fewer than the clip's frames in the median
    present interval, rounded up after a thousandth of a frame is taken
    off: 1 for 119.88 fps at 60 Hz, 0 at or below the present rate, and
    0 with no interval or no frame duration. A 120 fps clip at 60 Hz
    counts 60 skipped and 0 dropped for its 120 frames a second.
  - Its limit: a clip just faster than a whole multiple of the present
    rate sits on the rounding line. 60.000 fps on a 59.94 Hz panel is a
    ratio of 1.001, on the line itself; 120.000 fps on 59.94 Hz gets a
    cadence of 2 where one present in about 500 passes two over, so a
    present that drops a frame there counts it skipped. The X5's own
    rates on a 60 Hz panel come out right.
  - A locked pair's skips and drops count once a pair, by member 0's;
    an unlocked player's once a stream. `FramesShown` counts every
    stream's frame, a locked pair's twice a pair. So a locked pair's
    share dropped is of pairs, `dropped` over `shown` / 2 + `dropped`,
    as the overlay and `gui_smoke` count it.
- **The other counters.**
  - `unpaired_presents` counts presents that show the player's
    streams at different clip times, over every stream, locked or not.
  - The `pair_wait` stage, at each present while the clock runs and
    the pair is locked, is how far the clock's time the present is for
    (its latency ahead, without the A/V offset) is past the end of the
    pair on screen (member 0's frame's time plus its duration): 0 while
    the pair's interval holds it, never negative. Nothing is recorded
    while paused or for an open that isn't locked.
  - `pair_resyncs` counts the backstop's seeks (below).
- **The group base.** Once the pair locks, the cache learns the group
  (`FrameCache::set_group`). It runs its rules from Tg instead of from
  the presenter's playhead: each stream's current frame, its window,
  eviction, back-pressure and `playhead()`, which the upload thread
  starts its wanted list from. Tg is the newest time at or before the
  playhead at which both members hold a frame, worked out again as
  frames go in and the playhead moves.
  - From a seek or a step until every member has landed or failed, Tg
    is held at the playhead.
- **Catch-up.** The group has one `until`, which a member more than 2
  frames behind the clock raises, and a seek or a step clears. Each
  member whose newest frame is before it catches up to it, so both skip
  to the same frame.
  - While one member leads, `until` rises to the clock's time or the
    newest frame the other member holds, whichever is earlier: the
    member behind catches up to the one that leads and no further.
  - When every member trails the clock by more than 2 frames, `until`
    rises to the clock's time, so the pair trails together and catches
    up together, as each unlocked stream does. Capped at the other's
    newest frame there, as first built, neither lens ever moved the cap
    on, and a pair trailing together fell a frame further behind every
    three ticks of `catchup.rs`.
- **Seeks and the end.**
  - Keyframe landings that differ send both lenses exactly to the
    later one. The re-seek isn't counted as a second seek.
  - After an exact seek or a step, landings at different times send
    both to the earlier (a lens that ran out), unless both lie at or
    after the seek's time: then to the later.
  - A locked pair's clock is set from the earliest landing.
  - `check_end` ends the pair at the member that ends first.
- **After the end.** A worker that reached its stream's end, or
  failed, is idle until a request comes. A seek or a step the cache
  answers now gives it a place to go on from, the end of the run its
  landing is in, and it decodes on from there; one whose run reaches
  the stream's last frame stays ended and says `StreamEnded` no second
  time. After a failure its decoder is sought to that place, not taken
  to be at its last frame. This was an older fault of D34's idle rule,
  on one stream as on a pair: a request the cache answered after the end
  left the worker idle, so play froze at the end of the run it landed
  in. The mixed test's seed 44 found it on the lock.
- **The backstop.** When every member waits for room decoding ahead
  and no common time lies past Tg, the cache holds Tg at the trailing
  member's newest frame. It tells each member to seek there
  (`Insert::Resync`), leaving the clock where it is, and counts a
  `pair_resync`.
  - A waiter whose token has stopped isn't counted.
  - Each waiter carries the count of waits at which it began, so a
    late stopped waiter of an earlier open takes out only its own
    entry.
- **Slots.** A locked pair uses all of `MAX_SLOTS`, 6, whatever
  `gpu_slots` says (`SlotRing::set_pair`). That holds from the moment
  its lenses lock until the next open or a close, and through an
  unlock.
  - `SLOT_FLOOR` is 2 live slots a member, 4 for the pair. A slot
    dying below it, whatever open its frame was for, unlocks the pair
    with `LockRefused {field: "slots"}` and lets the cache's group go
    (`set_group(None)`) under the same status lock. Each lens's frame
    then shows as it comes, as D34's "two streams on few slots" says.
  - Dead slots stay dead for the player's life, so the floor is
    checked as the lenses lock too, under the status lock that locks
    them: a pair opened again after an unlock, or locking after slots
    died while its lenses opened, is refused with `"slots"` there, and
    the cache never learns its group. Locked below the floor, it would
    wait for good for a slot death that never comes.
  - `Player::fail_slot_allocations(n)`, doc-hidden, plants the GPU
    running out of memory for the next `n` slot allocations.
  - The 8 slots of P-LOCK's redirect aren't built.
- **Fallback.** A hardware failure on one lens moves only that lens to
  software, in place, through media's fallback wrapper (D14). The other
  lens stays on hardware, the lock holds, and the fallback is said once.
- **The app.** The raw view opens exactly two lenses with
  `open_locked(…, LockSpec::default())`, and any other count with
  `open_streams`. It passes `LockRefused` and `LensShort` over until
  M3.10 gives them notices. The overlay and the smoke run count a
  locked pair's drops of pairs and show skips apart (D40's note).
- **The controls' switches.** `LockSpec.test` (`LockTest`,
  doc-hidden) turns rules off for the tests' controls: `no_group_base`,
  `old_base_in_seeks`, `no_later_landing`, `no_resync`, `no_floor`,
  `no_end_on_failure`, `old_until` (the cap while both trail),
  `no_failed_landing` (a seek past a failed member's end), and
  `publish_delay`, which makes the upload thread wait that long before
  it publishes each frame of a locked pair. All are off by default.
  `Player::old_idle_rule(true)`, doc-hidden, puts the old idle rule
  back, for every open.
- `LockSpec.columns`, for the LRV proxy's two members over one stream
  (D71), waits for M3.14.

Why: picking each stream's frame on its own tears the seam unseen. An
all-or-none present on per-stream upload freezes the view whenever a
lens lags, since the lagging lens's partner frame is freed or evicted
before it arrives. The group base makes a common time always exist, and
the group `until` makes both lenses skip to the same frame. At 8K every
frame but the IDRs is a reference frame, so a slow lens can't catch up
by skipping decodes, and the pair must pace to it.

The slots: with 3, the pair on screen holds 2 Shown slots, one lens's
next frame takes the third, and the other lens's never gets one, since
the lock never shows a lens alone. That is M1's two-stream deadlock.
The plan says nothing of the ring after an unlock: it keeps its six,
the dead slots out of the live count, until the next open or a close
sets it from the setting again.

The fallback: reopening both lenses would gain nothing. Every X5
sample decodes bit for bit the same on VA-API, Vulkan Video and
software. Two software 8K decoders together run at 0.42× real time, and
the healthy lens would pay a software exact seek.

A failed member's end: without it, `check_end` never fires, and
`pick_pair` holds the last pair while the clock and the audio run on.
A member with no frame can't end the pair at a frame, so it unlocks it
instead.

Skips: a display slower than the clip passes frames over by design.
Counted as dropped, 4K120 at 60 Hz dropped half its frames on both
sides of P-LOCK's comparison, and the overlay and `gui_smoke` called
every 120 fps clip broken.

Tested:

- `crates/playback/tests/lock` holds the lock's suite: 32 tests on
  `PerStream` (one `SyntheticBackend` a stream, each with its own frame
  count, keyframe interval, start, cost and planted tables), on `Held`
  over it (lenses that hand each frame out only for a permit, skip a
  catch-up's frames for free, land an exact seek in a planted gap, and
  can fail a seek) and on lavapipe. Each check has a control that must
  fail.
  - `open.rs`: each planted fault is refused by its field's name, and
    the GOP fault file through `FfmpegBackend`. A member that can't
    open refuses with `"open"`; one whose first frame fails, gated so
    that the pair has locked first and ungated, refuses with `"open"`
    and lens 0 plays alone (control: a lens that decodes in its place
    stays locked); one that fails after its first frame while the group
    is pending ends the pair at [19, 19] (control `no_end_on_failure`
    plays on). A lens a frame short locks and says so once.
  - `pick.rs`: `pick_pair`'s property, at 100 000 cases apart, with
    three controls: each member's newest slot alone (a mixed pair), a
    first slot never given back (shown alone), and every first slot
    given back (the frame on screen taken down). Then all or none;
    `unpaired_presents` over every stream; `pair_wait` (below); drops
    once a pair, its control unlocked; and the pacing rule's own checks
    (below), each part failed by a run of its own.
  - `wait.rs` and `pick.rs`: `pair_wait` is 0 on time, 66.7 ms for a
    pair 2 frames late, and nothing is recorded while paused or
    unlocked; each check is the other's control.
  - `base.rs`: a seek past the windows lands both lenses; the group's
    `until` stays within the other lens; differing keyframe landings go
    exact to the later; a pair ends at its shorter lens; a shrinking
    budget resyncs the pair.
  - `catchup.rs`: a pair trailing the clock together, by a third of a
    frame a tick, never trails further than the unlocked streams (at
    most 3 frames); its control, `old_until`, trails by 8 frames and
    more.
  - `resume.rs`: a pair plays on from a seek the cache answers after
    the end (control `old_idle_rule`); a member that failed a seek
    decodes on from the cache; a seek and a step past a failed member's
    end land on its last frame (control `no_failed_landing`); an exact
    seek whose landings both lie late lands on the later (control
    `no_later_landing`).
  - `play.rs`, read back from the GPU:
    - The mixed run plays 64 seeds of seeks, steps, plays at three
      rates and pauses, with lens 1 at 2.5 to 3 times lens 0's cost,
      its own jittered. No pair is shown apart, by tag or by content,
      and its `open_streams` control counts both. Every locked play
      must follow its clock: its clock must start within 0.5 s, and
      once paused, the pair must come to the clock's frame (the last at
      the end), with a frame handed out, uploaded or shown at least
      every 0.5 s until it does. Its controls hold lens 1 back as a play
      begins: at the frame a seek lands on, the preroll waits and the
      clock never starts; `PREROLL_FRAMES` on, the clock starts and the
      pair stands at [2, 2]. With `old_idle_rule` on the locked runs,
      the check fails at seed 44, its clock never starting (2 runs of
      2).
    - The pacing test (below), and its controls.
    - Six slots are used on a setting of three.
    - Slots killed to 3, mid-play and mid-seek, unlock the pair with
      `"slots"`, and the pair opened again on the 3 left is refused
      with `"slots"` as it locks, and plays. Without the floor, both
      stick.
    - A read error on lens 1 mid-play ends the pair at its last frame;
      without the rule nothing ends.
- **The pacing rule** (`tests/common/pacing.rs`), over what a run
  showed at each present after its first 30 frames: the pairs presented
  are at least 80 % of the frames the slowest lens handed out
  meanwhile, counted alike; the time presented trails that lens's newest
  frame, as the present before saw it and never past the clock's frame
  then, by at most 2 frames; and play reaches the end. Several runs'
  share may be judged pooled, over 20 frames handed out or more, and
  fewer is too few to judge (`Unjudged`).
  - `a_locked_pair_paces_to_its_slowest_lens` plays four cases: on a
    90-frame clip whose clock moves a frame every 3 ms, lens 1 at 2.5
    to 3 times the frame period, both lenses slower than the clock, and
    lens 1 slow with the budget halved mid-play; and on a 60-frame clip
    at a frame every 6 ms, lens 1 slower than lens 0 but within the
    clock. The rule holds in each, the share pooled over the four.
  - No pair stands still longer than its slowest lens takes to catch
    up to where the clock was as it went up (`Case::longest_freeze`:
    that lens's cost a frame times the lag plus one, over the frame
    period, or the leading lens's window where that is longer, then 2
    frames and the 2 a held-up present moves the clock), plus the frames
    its decoder waited for a CPU (`Case::waited`, from schedstat).
  - A present gives its pair its own 4 ms to go up, and as long again
    as the engine's threads waited for a CPU since it (from schedstat,
    75 ms at most); a pair not up by then counts the present late, and
    the present waits 25 ms more before it gives up. Late presents
    number at most one, or a quarter of the frames handed out, over the
    three slow cases and in the fourth (`settled`).
  - No pair resyncs but where the budget was halved.
  - Controls, each must fail: the group base and `until` off, by
    trailing and late presents; a run a frame short of 20 handed out,
    `Unjudged`; the fourth case with every third pair passed over, too
    few pairs; at a slow case's own length, a pair whose freezes double
    at the clock and one whose catch-ups take five times its lag, the
    freeze bound, though both keep to the rule; and the fourth case with
    each slot published 4 ms late (`publish_delay`), too many presents
    late (10 late of 24 to 25 handed out, in 3 runs).
- `engine.rs`: `a_fallback_on_one_lens_keeps_the_pair_locked`
  (`FaultBackend` with a plan on lens 1 alone; its control puts the
  fault on both); one stream and two play on from a seek the cache
  answers after the end, and a seek and a step it answers there play
  past their run (each with the old idle rule as its control);
  `frames_a_slower_display_passes_over_are_skipped_not_dropped` (60
  skipped and 0 dropped for 120 fps at 60 Hz, a stall dropping beyond
  its one skip; control: presents at 120 Hz drop what they pass over).
- App: `raw.rs`'s `the_raw_view_locks_an_mp4_pair` (the Matroska
  control refused with `"timing"`); the smoke run of a camera pair
  muxed as MP4, locked, 0 unpaired, 0 resyncs and `pair_wait` recorded
  (control: the Matroska pair refused, no `pair_wait`).
- `tier2_playback`'s Tier 1 `the_bench_harness_plays_a_locked_pair`
  reads pair64's corner codes back from both slots, on lavapipe:
  - on every frame shown unthrottled, and at 100 seek landings;
  - in real time, by the tags.
  Its controls, planted, must fail: the run unlocked, which the slot
  hashes of `zero_copy_pair_matches_copy` call broken; lens 0's slot
  read for both; lens 1 a frame late; lens 1 from another landing.
- Tier 2h, pending odin:
  - `samples_lens_pairs_frame_locked`: 100 exact seeks land both lenses
    on one frame by pts. Real-time play of clip 9's master and of the
    2×3840² perf pair shows 0 unpaired. On the perf pair, both slots'
    corner codes are read on every frame and must equal each other and
    the tags.
  - `zero_copy_pair_matches_copy`: path B's slots, and path A's where
    the GPU imports DMA-BUFs, hashed against the same decoder's copy,
    locked. A zero-copy run that fails, stalls or doesn't hold the
    lock fails the test; only one that keeps no frame on the GPU, or
    has one refused, skips.
  - `gui_smoke`'s X5 raw view fails when its lenses didn't lock, or any
    present showed them apart or the pair resynced, and its share
    dropped is of pairs; `the_gates_fail_what_they_say` plants a
    document for each.
- **P-LOCK** in `bench_playback_x5_raw`: each X5 mode played as the app
  plays it, unlocked then locked, with the locked rows beside the
  unlocked and a verdict.
  - A real-time present owes a new frame when its clock ran into a
    later frame since the present before, short of the clip's end, and
    the first present after a loop's seek back owes the play's first
    frame (unless at the end). So a present owes at most one, however
    many frames its clock passed, and none while the clock stands: at
    the end, and through a loop's seek, landing and preroll.
  - The share presented is the new frames put up (new pairs, locked),
    after the first second, over the presents that owed one. The share
    dropped is the frames dropped a lens after the first second over
    those presents: the locked count as it is, the unlocked divided by
    its streams. Skips are recorded beside, not judged.
  - Pass at 8K30, 5.7K60 and 4K120: 0 unpaired, the lock held, no
    stall, at least 99 % presented, and drops at most 1 point over the
    unlocked run's. Redirect (8 slots) when only those numbers fall
    short. Kill when a pair shows apart, the lock comes undone or is
    refused, a pass stalls (its frame standing 5 s while its clock
    runs), or no present owed a frame.
  - At 8K25 on path B: Pass with 0 unpaired and the pacing rule met
    over the real-time pass up to its first loop, with the pairs,
    drops and `pair_wait` of every second that dropped; Kill when the
    pair trailed by 5 s of frames or more (froze), or as above;
    Redirect when the rule fails otherwise.
  - `p_lock_scores_the_presents_that_owe_a_frame_and_drops_a_lens`
    scores synthetic passes: 4K120 at 60 Hz (each present owing one
    and skipping one, both sides; dropped only the frame each loop's
    restart passes over, equal on both sides) and a 5.7K60 master
    looping every 3.17 s Pass. Their controls, a pair held back at one
    present in 20 (4K120) or 40 (5.7K60), and a 5.7K60 pass standing
    still for each loop's last 4 frames, Redirect by the presented
    share alone; drops 1 in 40 over the unlocked run Redirect by drops
    alone; a pass standing still while its clock runs is Kill.
  - Odin's first run of the 4K120 row, scored as first built (wall
    seconds × the rate for presented, the unlocked drops not divided,
    no skips): 1193 pairs in a 20 s pass, 49.74 % presented, dropped
    49.35 % a lens locked against 98.61 % unlocked (1124 and 2246
    frames). By hand under these rules: about 1133 new pairs after the
    first second over at most 1140 presents owing one (60 a second for
    19 s, the loops' standing presents owing none), so about 99.4 %
    (1133 of at most 1140) or more presented; the 1124 frames passed
    over locked and the 1123 a lens unlocked are one a pair shown, the
    cadence of 119.88 fps at 60 Hz, so skipped, and dropped about 0 on
    both sides: Pass, pending odin's rerun.
- The suite's time on the cloud box (4 Xeon cores, lavapipe): 5.3 to
  5.7 s alone (3 runs), within the plan's 10 s, and 6.7 to 7.1 s beside
  4 busy loops (10 runs, none failed).
  - By file, alone, the tests' own times summed (they overlap, so the
    sums pass the suite's): `play.rs` 5.9 to 6.1 s, `base.rs` 2.1 to
    2.2, `open.rs` 0.9 to 1.2, `resume.rs` 0.8 to 0.9, `pick.rs` 0.8,
    `catchup.rs` 0.3 to 0.4, `wait.rs` and `main.rs` under 0.1. Beside
    the busy loops: 7.1 to 7.5, 2.5 to 3.0, 1.5 to 2.2, 1.2 to 1.7, 1.1
    to 1.5, 0.4 to 0.5, and under 0.15.
  - The longest tests: the pacing test, 2.7 to 2.8 s alone and 3.0 to
    3.6 s loaded; the mixed run, 1.6 to 1.8 s alone and 2.0 to 2.6 s
    loaded; the shrinking budget 0.9 to 1.0; the slot floor 0.8 to 1.0;
    the seek forward while lens 0 leads 0.7 to 1.0; the failure mid-play
    0.7 to 1.1; the GOP fault file through FFmpeg 0.4 to 1.1.
  - `play.rs` alone, 20 runs beside the busy loops: 5.3 to 5.8 s, none
    failed. Over all 33 runs a pacing case counted 1 late present 3
    times in 132, and 0 otherwise, and the publish-delay control counted
    8 to 10 late against 24 or 25 handed out every time.
  - Every control whose freeze is for good calls the player stuck after
    0.5 s of nothing moving (`Wait::StuckFor`): `base.rs`'s seek forward
    with the old base in seeks and its resync without the backstop, and
    `play.rs`'s floor and failure controls, where the slots die before
    the freeze. `STUCK`'s 1.5 s is left to the floor test's own checks,
    which give up there rather than wait out `WAIT`. Beside the busy
    loops the floor's mid-seek case once found the seek's frames up
    before its failures were planted; the failures go in first, once the
    open's frames are up.

Revisit if: P-LOCK redirects (8 slots for a pair) or kills (a design
note on the upload schedule before M3.10); odin shows a pair apart by
corner code that the tags missed; path B's two-lens pool passes the
plan's 707 MB; a camera's lenses start apart (`LockSpec.offset`) or
come in a container without tables; a display rate near a whole
multiple of a clip's counts its drops as skips; or M3.14's LRV proxy
needs the group's members over one stream.

*Noted 2026-11-12 (Pat's answer of 2026-11-11, the review-fix slice):*
no cap for now. When every member trails the clock, `until` stays
uncapped, as built: the pair slides behind as one lens alone does, each
freeze bounded by its lag. odin's 8K25 path B row showed no slide. M3.10
no longer waits on the question (plan amendment 7). A mode that shows
the slide (M3.10's stitched `gui_smoke`, a slower part) goes back to Pat
with its numbers; a cap is a playback change.

*Updated 2026-11-14 (the parking pass):* odin has run the Tier 2h rows
above, and they passed in PR #34 at 04d15be (073715b,
`hw-reports/odin-04d15be-m38b.md`, 2026-11-11).
`samples_lens_pairs_frame_locked` passed: 100 exact seeks landed both
lenses together, real-time play of clip 9's master and of the 2×3840²
perf pair showed 599 pairs each with none apart, and the perf pair's
600 pairs of corner codes were unpaired 0 by tag and 0 by code
(`hw-reports/m38b/lens-pairs.log`). `zero_copy_pair_matches_copy`
passed five runs of five (D77). `gui_smoke`'s X5 raw view presented
100 % with 0 dropped. P-LOCK passed in every mode with 0 unpaired and 0
resyncs, the 4K120 row at 100.09 % presented against 100.35 % unlocked,
which is the rerun the 4K120 bullet above waits on (plan amendment 6).
odin's run at 1a7a64e (PR #40, 2026-11-14) passed the three tests
again. The words "pending odin" above are kept as history.

*Updated 2026-11-29 by D70 (M3.10):* the app no longer passes
`LockRefused` and `LensShort` over ("The app" above). `LockRefused` is
a warning, "The lenses can't be played as pairs", with words of its own
for each of `lock::field`'s names, the slot floor's `"slots"` giving the
GPU memory notice's advice and a failed member's `"open"` its own, and
"shown as its lenses"; `LensShort` is a note of which lens has how many
fewer frames ("Track 1" until the window has a rig to name its block,
then the lens the rig binds to that track: "Lens A, track 1" under the
X5 row's Reversed binding, "Lens B, track 1" after Swap lenses) and that
the pair ends at its last, said only while the lock is `Locked` (D70's
fix round, 2026-11-30, R31 and R30). The player
says each once, at the open, and the snapshot that came with it can be
from before the open, so the app holds each event with the open it came
in (the snapshot's `epoch`) and judges it by the first fresh snapshot:
one from a file since closed is dropped, and one whose status or frame
counts the snapshot doesn't bear out isn't said. An event carries no
open's identity (D36), so a last file's late event can't be told from
the next file's when both pairs refuse on one field, or both are short
by the same lens and count: the notice is then true of the next file
all the same. A locked pair
is stitched through the project's rig (D70), and a refused one shows as
its lenses with the notice.

*Updated 2026-12-04 by D71 (M3.14):* `LockSpec.columns` (above, "waits
for M3.14") is built, and the Revisit's "M3.14's LRV proxy needs the
group's members over one stream" is answered as the code answers it:
the proxy opens `open_locked(lrv, [stream, stream], LockSpec { columns
})`, two members over the LRV's one stream, each decoding it and
keeping its columns, its frames going to the slot of its place, the
player stream it is; `VideoRequest.place` carries that index to the
backend only so that a test backend (`PerStream`) can key a member's
cost or hold (decoders ignore it). The upload pass reads each member's
columns by its place (`members[k]` takes `columns[k]`) whatever the
group's status, so a refused group's members
still show their halves. Held by
`two_members_over_one_stream_lock_and_show_their_columns`,
`a_packed_proxy_never_shows_its_halves_apart` (0 presents apart over
its seeds, every slot a half wide; its lock-off control, the lock
refused by a one-frame offset, above 0),
`per_stream_slows_the_place_asked_for` and
`a_members_columns_hold_whatever_the_groups_status`.

## D68. Schema 2: each media's source, with the calibration, geometry, tune and gains its render reads

*2026-11-13, M3.9. From `docs/design/m3-plan.md` section 11, its D68
(section 23) and amendments 5, 7 and 8. Updates D47, D48 and D57,
whose notes of the same date say what changed in each.*

What, as `crates/core/src/project/` has it:

- **`Media.source`** (`project::source`), read with `#[serde(default)]`
  so that a schema 1 media, which has none, reads as `{"kind":
  "equirect"}`: `equirect`, `dual_fisheye` (a camera's two fisheye
  lenses) or `eac_pair` (a camera's two EAC tracks, for M3.18), tagged
  by `kind`. A dual-fisheye source holds the `camera` (make, model,
  firmware, serial), its two `tracks` and `front_track`, the
  calibration snapshot, the `geometry` (D64's conventions, with their
  status and evidence), the `tune`, the `gains`, and the `profile` it
  was tuned from (a name and the hash of its file, or null).
  **`Media.caps`**, the nadir and zenith caps (M3.20), sits beside it.
  The geometry, the parsed calibration sets and the tune are sphere's
  own types (`Geometry`, `LensCalib`, `CalibTerms`, `Tune`,
  `LensTune`, given serde); the gains and their analysis input are
  core's, since sphere can't name core. sphere's `Calibration` isn't
  stored, only the snapshot it is made from
  (`CalibSnapshot::calibration`: `src` the canvas's height, `dst` the
  window's side).
- **The calibration snapshot**, raw and parsed: the canvas
  (`[2 × src, src]`), field 27's window and its offset, the four
  calibration strings as the file holds them (`raw`: V1, V2, V3 and V6,
  each null when the file has none), their `hash`, and the V3 and V6
  sets as a rig reads them. Every hash is 16 lowercase hex digits of
  core's FNV-1a 64: the snapshot's over the raw strings in generation
  order, each ended by a NUL byte (camera's `Calibrations::hash` reads
  the same bytes, and `camera_source` checks the two agree); an Auto
  track's `basis` over both lenses' `ypr_deg` and `q_per_m`
  (`gains_basis`); a profile's over its file's bytes.
- **Gains beside the tune**: `off`, `fixed` (an RGB gain a lens) or
  `auto` (a rate, one log ratio a sample, the basis the track was
  measured under, the file and frames it was measured on, and the
  estimator's version), so every renderer reads the same numbers and
  none measures them again.
- **Every key is written, and every key is read.** An optional value
  is written as null, and leaving a key out of a source is refused as a
  misspelt one is (`deny_unknown_fields`, with each `Option` read
  through `Option::deserialize`), so a hand edit that drops
  `"profile"` or a V6 reading's `"prism"` is caught rather than read as
  none. A media's own `source` and `caps` are held the same way: a
  schema 2 media without either, or with either null, is refused, and
  `#[serde(default)]` on them serves only schema 1, whose media never
  wrote them; a schema 1 file holding either is refused as edited (the
  M3.9 review's N1, N3 and N13). `set_stitch`'s optional keys, an
  edit's and not the file's, are the exception.
- **No proxy field**: the LRV is a viewer's convenience, found by name
  and trailer each time (plan section 15), never in the project.
- **One schema for all of M3**: the EAC pair and the caps are in it
  before M3.18 and M3.20 build them, so M3 has one migration, and any
  later change to this shape is schema 3, with a migration and a
  fixture of its own.
- **Three ops** (`Edit::OPS` from 21 to 24, each with its inverse, the
  old value): `set_source {media, source}` replaces the whole source;
  `set_stitch {media, tune?, gains?, profile?}` the whole tune, the
  whole gains or both (at least one, only on a dual-fisheye source; a
  profile only with a tune, which sets it, where a tune without one
  clears it); `set_caps {media, caps}` both caps.
- **Who builds a source**: never core, which reads no file.
  `media::project::camera_source` reads a camera file's trailer again,
  through camera's `stitching`: the geometry is the table's row with the
  generation the file's field 136 names (never `known::lookup`'s row as
  it stands, which reads V6), the tune `Tune::default()`, the gains off
  and the front track 0. It ends with `DualFisheye::check` on the source
  as the media it becomes (the M3.9 review's R7): a camera file whose
  source `validate` refuses at the default tune (a θ_frame under the 95°
  the default feather needs; a lens's ξ at −1 or below) stays an
  equirect with `not_equirect` and `no_calibration`, carrying
  `validate`'s words, as a file without a calibration a stitch reads
  does. `trailer_source` is the same source unchecked, which a whole
  source in an agent's `set_source` is compared with. Agents' `project
  create` and `add_media` call `camera_source` now, and `set_source`'s
  camera form reads `trailer_source` and checks it with
  `DualFisheye::check`, refusing it `bad_edit` where the check fails
  (D57's note); the app's open flow takes it in M3.10.
- **Only an edit changes a stored geometry** (plan 11.4). When the
  table's entry for the camera is settled, or provisional on other
  evidence, and the stored geometry is provisional
  (`media::project::superseded`: the table keeps no date, so "newer"
  is read as "other", and the words name such an entry "a different
  guess", never a newer one, since an older build reading a project
  made under a later table finds its own guess different too: the M3.9
  review's N4),
  `spherecut render` and `frame --project` warn
  `provisional_geometry` with the table's evidence, and agents'
  `project` summary gives it as `superseded`; the project renders as
  stored. `check` advises `provisional_geometry` whenever the stored
  geometry is provisional, superseded or not, and names the table's
  evidence when the table has superseded it; no call reaches that
  advice before M3.11, since `not_yet` refuses the project first.
  `an_old_project_renders_the_same_bytes` (render's `tests/project.rs`)
  holds a project made under an older guess to the render of its
  numbers written out by hand, bit for bit, while a fake newer table
  entry of the other binding supersedes it, and that entry's render as
  the control.
- **Until M3.11** every project renderer outside the window
  (`spherecut render`, `frame --project`, and agents' `look`,
  `compare`, `check` and `render`) refuses a project whose clip's media
  is a camera's pair with `not_yet`, rather than render one lens as an
  equirect (plan 14), with advice for the pair's kind (the M3.9
  review's R9): `frame --reference` shows two fisheye lenses
  stitched, and nothing stitches an EAC pair yet, so its advice names
  no flag of frame's; the window's export refuses such a file by its
  streams (M3.0).

**`validate`'s rules for a source** (plan 11.2, with what M3.9
settled). No I/O. Each refusal names media N's field path, with
`out_of_range` for a bound (NaN and infinity lie outside every bound)
and `invalid` otherwise, and the first refusal is the one given. An
equirect media gets the caps' rules alone, and an EAC pair its tracks'
too. A dual-fisheye source, in this order: its tracks differ, and the
first is the media's video stream (plan 11.1's rule, which the M3.9
review's R6 holds every client to); its `front_track` is 0 or 1; the
generation the geometry reads has its set in the snapshot; the
snapshot's hash is its raw strings'; the canvas's height and the
window's width above 0 (`Rig::build`'s own rule, named by field
before the span below is read from them); each of that set's
principal points within the span of its square the canvas map shows
(0 to src, or the window under map B), as a lens whose axis is out of
frame covers nothing of its slot (the M3.9 review's R2, which also
gives such a lens θ_frame 0, so the tune's centre can't take an axis
out unrefused); for each lens the tune's yaw, pitch and roll within ±15°,
its centre within ±64 canvas px, the radius scale 0.9 to 1.1, θ_max
85° to 110°, `xi_delta` within ±0.15 and ξ + `xi_delta` above −1; the
feather 0° to 15° and q 0 to 3.34 m⁻¹ (D ≥ 0.3 m); fixed gains 0.25 to
4, or an Auto track with a rate above 0, a sample at least and finite
ratios; the caps (5° to 35°, an edge of 0° to 5°, their other numbers
finite); then one `Rig::build` at the calibration's square, whose
`PastLimit` is θ_max's `out_of_range` ("past its lens's limit") and
whose other refusals are `invalid` ("makes no rig"); each lens's
feather bound; and the coverage rule. Every bound comes before the
rules that build the model, so a value out of its range is named as
such, never as a rig that won't build. A call that builds the rig, as
a camera project's edit does, takes 0.034 to 0.037 ms in a debug
build.

- **The feather's bound is floored at 0**: h ≤ max(0, min(θ_max,
  θ_frame) − 90°) for each lens, θ_frame from the snapshot, geometry
  and tune. Where θ_frame falls under 90° (on the schema 2 fixture's V6
  set under map A, from a radius scale of 1.09507 on lens 0 and 1.09082
  on lens 1; 89.60° and 89.25° at 1.1), or θ_max is under 90°, only a
  feather of 0 validates: a hard switch at the lenses' equal θ, which
  makes no hole of its own (plan amendment 5), and the coverage rule
  still holds the masks to cover. 11.2's band of 85° to 110° for θ_max
  stands.
- **The coverage rule**: lens b holds every direction within
  a_b = min(θ_max_b, θ_frame_b) − asin(min(1, q·|c_b|)) of its axis
  (lens_from_rig_b⁻¹ · ẑ), since the parallax-corrected ray turns a
  direction by at most that arcsine. The directions neither holds are
  two caps of 180° − a_b about the axes' opposites, which are empty
  together exactly when a_0 + a_1 ≥ 360° − γ, γ the angle between the
  axes. The LOD's margin is left out. Against `Rig::weights` at LOD 0
  on a grid of 29,160 directions: it agrees within 0.05° where θ_max
  binds, and refuses about one radius-scale step of 0.0025 (0.2° to
  0.4° of summed cap) that would render whole where θ_frame binds; the
  other way, in three yawed sweeps it passed one 0.05° step before the
  grid was whole, the holes narrower than LOD 0's margin. The tunes it
  passes (the default, the fixture's, lens 0 at θ_max 85°, lens 1
  yawed 5° at q 3.34) leave no hole; those it refuses leave them (both
  lenses at 85°: 8,126 directions, a ring; both at 95° with lens 1
  yawed 15° at q 3.34: 2,302). With the feather's floor it answers
  PROGRESS's open list for 11.2 (M3.3's note: a θ_max of 85° to 90°,
  θ_frame under 90°, a tilt that leaves directions unweighed, a
  feather under the parallax angle at high q): each is a feather of 0,
  which validates, or a hole neither mask covers, which this rule
  refuses.
- **`xi_delta` within ±0.15**, and ξ + `xi_delta` above −1 (the
  review's F038, the rule `Rig::build` applies): the range reaches as
  far as the radius scale's 0.9 to 1.1 moves θ_frame on X5-shaped sets
  (−0.1428 to −0.1451 moves it as far as 1.1 does, and +0.0975 to
  +0.1241 drives it to the model's limit, as 0.9 does), rounded
  outward, so the sum rule binds only where ξ is within 0.15 of −1. On
  X5-shaped sets the limit is 120.00° at `xi_delta` 0 and 117.72° at
  +0.15, so it never binds inside θ_max's range.
- **`front_track` is 0 or 1** (`out_of_range`, "is neither 0 nor 1"),
  checked second, before anything builds a rig of it.

**Where a stored tune sits.** Under stored extrinsics a lens's tune
turns it in the view frame as `sphere::rig` composes it
(lens_from_rig = E_b · F · Q_tuneᵀ · T_b · S, D33's note of
2026-11-01), so for a twin whose E_b holds a quarter or half turn of
roll the tune turns the lens that far off from the way it looks
through the lens. Whether a tune should sit in each lens's own view
frame, as it does under fitted extrinsics, is M3.6's question (M3.3's
open list for 11.2): its fit settles the extrinsics. Schema 2 stores
tunes in the frame as composed now, so moving the frame changes what
every saved tune renders, and needs schema 3 with a migration that
turns each stored tune into the new frame.

Why: every render reads only the project, so the CLI and agents match
the window with no trailer reader, a project still diffs (D47), and an
agent never makes a calibration (D57). The raw strings and their hash
let a later build parse them again and refuse a source whose
calibration isn't its file's. One schema for M3 is one migration
instead of three. The bounds come first so that a mistake is named by
its field, and the coverage rule refuses what would render black (a
hole is a seam no blend fixes) before it is saved.

Considered: adding each media's source to schema 1's `Value` before
the typed read, which would lose `from_json`'s line and column; storing
only the hash and reading the trailer on load, which every renderer
would then need; a feather bound with a floor tied to q, which
amendment 5 found needless; the LOD's margin in the coverage rule,
which depends on the render's size.

Revisit if: M3.6 moves the tune's frame or replaces `TzSign` (D48's
note), either of them schema 3; Pat chooses another format for D47;
the coverage rule refuses a tune that renders whole and that Pat
needs, or passes one that leaves a hole wider than a texel.

*Updated 2026-11-28 (M3.6's first commit, F021):* schema 3, the
translation's reading. `Geometry`'s `tz` was a sign on the stored
translation, as stored or negated. The review's F021 asked what the
second value should be before M3.6's fit ranks them, since a stored
[R | t] has two standard meanings and a flipped sign is neither: t_1
is lens 1's centre in lens 0's frame (as stored), or the extrinsic
translation of x_1 = R · x_0 + t_1, whose centre is −Rᵀ t_1 with R
taking lens 0's frame to lens 1's (camera centre). The type is now
`sphere::rig::TranslationConv`, `AsStored` or `CameraCentre`, under
the same key, `"tz"`: `"as_stored"` or `"camera_centre"`. `Rig::build`
gives c_1 = rig_from_lens_0 · t_1 as before under the first, and
c_1 = −rig_from_lens_1 · t_1 under the second, which is
rig_from_lens_0 · (−Rᵀ t_1) with R = lens_from_rig_1 · rig_from_lens_0,
so it turns with lens 1's rotation, tune included, where the first
turns with lens 0's. At stored angles of (0°, 0°, 90°), untuned, the
first is (tx, −ty, −tz) in the rig's axes and the second (tx, ty, −tz)
under a turn about Y and (−tx, −ty, −tz) under one about X
(`rig_camera_centre_is_minus_r_transpose_t`): either way lens 1 stays
behind lens 0, and on the X5 the two lie a fraction of a millimetre
apart, where the negated t moved each centre about 32 mm. Fitted
extrinsics read their measured translation as
stored, as before, and the tune's frame under stored extrinsics is as
composed before (M3.6's choice 18 is a later commit's). `synth::lens`
composes both readings with its own code (`TruthTz`), and
`lens_against_sphere.rs` holds the two against each other.

The negated t, lens 1 in front of lens 0, is no value of the type. It
stays as a must_fail control alone: it is exactly the as-stored rig
with both lenses' centres negated, which at a stitch distance q sees
what the rig sees at −q
(`rig_tz_negated_is_as_stored_at_negative_q`), and controls reach it
through `spherecut_boundary::negated_t` on a model rig and
`RigTruth::negated_t` on synth's truth, so the instrument's "tz
flipped" plant and its numbers are as they were. The CLI's
`--geometry` takes `tz=as-stored|camera-centre` and refuses
`tz=negated`.

Schema 2's migration: `"as_stored"` means the same in both schemas
and reads as it stands, so `schema2.spherecut` loads as the project it
was saved from. A schema 2 file whose `"tz"` is `"negated"` under
stored extrinsics is refused (`invalid`, naming the media's id and path
and the key): no reading of schema 3 renders what that file rendered,
no table row ever wrote it, and taking it for either reading would move
the seam silently (under fitted extrinsics, which never read it, see
the note of 2026-11-29 below). The
message says to set it to `"as_stored"` and check the seam, or to make
the source again from its file. `"camera_centre"` in a file marked
schema 2 is refused as edited or mislabelled, as a later schema's keys
in a schema 1 file are, and `"negated"` in a schema 3 file is
`malformed`, no variant of the type. Considered: reading `"negated"`
as the camera centre, which is a different place for lens 1 (about
32 mm off on the X5) under a word that never meant it; and keeping a
third variant for it, which would leave in the fit's space of
candidates a layout that is no reading of a stored [R | t].

*Updated 2026-11-28 (M3.6, where a stored tune sits):* the tune's frame
stays as composed, lens_from_rig = E_b · F · Q_tuneᵀ · T_b · S, and
nothing moves: no schema 4, no migration. "Where a stored tune sits"
left the question to the fit because a twin whose E_b holds a quarter
or half turn of roll would turn a tune that far off from the way it
looks through the lens. The row the fit left (D64's note of this date)
is no such twin: it keeps the −90° roll offset, so on Pat's X5 its E_b
lies 0.48° from the identity for block 0 and 0.91° for block 1 on the
V6 angles (0.40° and 0.93° on V3's), which is what the placeholder's
did (0.49° and 0.91°), the stored yaw and pitch being under a third of
a degree and the stored roll within a degree of 90°. A tune under the
row therefore turns each lens in its own view frame to within a degree:
a 1° turn about one of the lens's axes leaks under 0.02° into the other
two. A stored tune renders what it was made to render either way; the
frame decides only what its three numbers mean. The other answer,
composing the tune after E_b so that it sits in the lens's own frame
exactly, would change what every saved tune renders and need a
migration that turns each stored tune by its E_b, for a difference of
that size under this row.

This holds for the row, not for the space: 864 of the 1152 `EulerConv`
values carry another roll offset, and under one of those a tune would
sit a quarter or half turn off. No tool saves a tune under such a
composition today: `frame --geometry file=` renders under one and saves
nothing, and a project's source takes the table's geometry with a
binding. Revisit if M3.12 settles a row whose roll offset isn't −90°,
or before a tool first saves a tune under a geometry that isn't the
table's: the tune is then moved into the lens's own frame, with a new
schema, before any such tune exists.

*Updated 2026-11-29 (M3.6's fix round, R16):* schema 2's migration
refused every `"tz": "negated"`, though fitted extrinsics never read
`"tz"`: `Rig::build` read their measured translation as it stands,
lens 1's centre in lens 0's frame, which is what schema 3's
`"as_stored"` reads it as. Under fitted extrinsics `"negated"` therefore
rendered what `"as_stored"` renders, and it now loads as `"as_stored"`
and saves so, where the refusal's words ("puts lens 1 in front of lens
0 ... check the seam") were false of it. Under stored extrinsics it is
refused as before, and beside extrinsics that are neither it is left to
the typed read (`a_schema_2_file_migrates_to_schema_3`). An undo
history beside a schema 2 project is read by schema 3's types as it
stands: one whose steps hold `"negated"` doesn't read, and the project
opens with a fresh history and a notice, as a2-plan 3.3 has any history
that doesn't read do.

*Updated 2026-11-30 by D69 (M3.11):* the project renderers outside the
window render a camera's `dual_fisheye` pair stitched by its stored
source, so "no call reaches that advice before M3.11" and "Until
M3.11 ... refuses ... with `not_yet`" (above) are history: `spherecut
render` and `frame --project` warn `provisional_geometry` where the
table has superseded the stored geometry and render the pair as
stored, and agents' `check` advises it whenever the stored geometry is
provisional. Every renderer refuses by one rule and in one set of
words (`spherecut_export::source`): an equirect source on a file of two
or more lenses (a schema 1 project, a file with no calibration, Treat
as equirect), which would show lens 0 alone, and a camera the table
won't stitch are `not_equirect`, and a GoPro EAC pair is `not_yet`
until M3.18, before the offline check, with advice that names no flag
of `frame`'s; a camera's pair whose lenses the frame lock refuses is
`not_equirect` too, once both lenses' decoders open and before any
frame renders (the M3.11 review's R1). The window's export follows the source as the rest do and
refuses no camera's file by its streams.

*Updated 2026-12-03 by D72 (M3.15):* M3.15 changes no stored shape and
bumps no schema: an analysed track is the `Gains::Auto` this entry
gave, its 4 Hz instants stored as `Sampling::Every { n }`, n =
round(fps / 4), with `rate_hz` fps / n, and its file as
`Analysed::Master` or `Analysed::Lrv`. `validate` now bounds an Auto
track's every ratio within ±ln 16, Fixed's reach, and still refuses an
Auto with no samples.
Match now's Fixed pair is held to Fixed's 0.25 to 4 as any is: an
answer past ln 16 in a channel records nothing and shows validate's
words, where the analysis clamps an Auto track to ±ln 16 (D72).

## D69. Export from the pair

*2026-11-30, M3.11. From `docs/design/m3-plan.md` section 12, its D69
(section 23) and amendments 4, 6, 7, 9 and 12. Updates D52 and D56,
whose notes of this date say what changed in each; the notes of this
date under D57, D64, D68 and D70 say what a render makes of a camera's
project now. The plan's row lists D69 under M3.1 and M3.11: M3.1's K1
chose the pair's decode path (D52's update of 2026-11-01), and M3.11
built the export on it.*

What, as `crates/export/` and the surfaces that drive it have it:

- **The pair's decode, on K1's path** (amendment 4): a clip whose
  media is a `dual_fisheye` source decodes its two lens tracks through
  two download decoders (`HwOutput::Download`), stepped in turn on the
  one `export-decode` thread. Under `Decoder::Auto` the path is K1's
  rule (`pipeline::pair_decode`): Vulkan Video download where doctor's
  decode checks (`ExportJob.decode_checks`, the window's own, or run
  once by the export when none are given) say Vulkan Video decodes the
  lenses' format, else VA-API download where they say VA-API does and
  the render node is there, else software with why; each hardware path
  goes on in software if it can't, and the report's `decode` gives the
  path (`vulkan` among them now) and what it fell back from. `Vulkan`
  asks for Vulkan Video whatever the checks say, and `Software` never
  tries. huginn's K4 decides huginn's path the same way, from its own
  checks.
- **A held pair whose times must match**: the decode stage zips the
  lenses by clip time, each lens's frames held for the output frames
  they cover, and two frames that should be one pair at two times fail
  the export `lenses_apart`, with the pair's number and both times
  (`a_pairs_lenses_are_zipped_at_one_time_or_the_export_fails_lenses_apart`).
  A pair whose timing the frame lock would refuse (D67's open checks,
  written again over the tracks' tables and each lens decoder's info
  in `source::pair_refusal`) is refused before any frame
  (`cannot_export`), in words that name the first field in which the
  lenses differ and say the window shows them as its lenses.
  Damage and concealed frames are said per lens, named by the lens's
  label ("Lens A, track 1", `warning::lens_label`), and a lens that
  can't decode on its path fails the export naming it.
- **The end where the player ends the pair**: at the shorter lens's
  end, the earlier of the two decoders' durations, never their frame
  counts (`plan::pair_end`, amendment 6); the trim's end and the audio
  are brought back to it (`plan::ended_at`), a pair that ends at or
  before the trim's start refused naming the lens that ends it, and
  look, compare and `frame --project` end a pair's frames by the same
  rule, so that their last frame, valid range and sheet are the
  export's (M3.11's fix round, R6 and R27,
  `a_short_lenss_pair_ends_where_the_export_ends_it_in_look`,
  `a_short_lenss_pair_ends_where_render_ends_it_in_frame`); and where
  the counts differ the result carries
  `lens_short` in the viewer's words ("Lens A, track 1 has 1 fewer
  frame than the other lens", `warning::lens_short_words`, which the
  window's notice calls too: amendment 12). The window's export of
  `InsvFault::LensOneFrameShort` ends on the frame the player ends on
  (`a_lens_short_pairs_export_ends_on_the_players_last_pair_in_its_words`).
- **Memory held to K3's bound**: the decoded channel counts pairs, two
  in it (`DECODED_AHEAD`), so a pair holds about 10 lens frames, 221 MB
  at 8K, before FFmpeg's own frames and the download pools; K3 holds the
  pair's peak growth to 2.2 times one lens's (4.3), and where an export
  grows past it the levers are, in order, the software fallback's frame
  threads, the download pool's size, the channel's 2 → 1, then M3.11b's
  decode onto the export's own device. None is applied: odin's 8K30 row
  of `bench_export_4k30_from_insv` records the growth beside its bound
  and says whether one is needed. Since the M3.11 fix round (2026-12-01)
  it measures each run in a child process of its own that has run no
  other export, as K3's runs were; it measures the whole export, so its
  growth holds the render's and the encoder's buffers beside the
  decode's, which K3 measured alone.
- **D56's viewer-first pace, counted in pairs**: while the viewer
  plays, M2.10e's `stand_aside` holds every stage until the UI hasn't
  passed for `AT_MOST` (100 ms); only then is the viewer's lead read at
  all (it is always there while the viewer doesn't play), and for a
  locked pair it is `pairs_ahead`,
  the clip times after the shown pair at which both lenses hold a
  Ready slot, against each lens's share of the slots (`pair_lead`), so
  that one lens running ahead while the other lags is no lead.
  `the_export_yields_while_a_locked_pairs_lens_lags` holds lens 1 back
  with lens 0 two slots ahead and sees the export yield;
  `Controls.per_slot_lead`, the count of Ready slots of any stream as
  before, is its control and finds a lead.
- **The master only**: the export reads the camera's `.insv` it was
  given, never its LRV (D71: never for export).
- **Refusals by name, one set of words for every surface**
  (`spherecut_export::source`): an equirect source on a file of two or
  more lenses (a schema 1 project, a file with no calibration, Treat as
  equirect), which would render lens 0 alone, said by what the file is
  so that only a file the window offers Stitch it for
  (`CameraFile::stitch_it`, one predicate for both) is offered Stitch it
  or `set_source`, and a pair with no calibration, a camera the table
  refuses and streams of no camera's pair each get their own words
  (the M3.11 review's R4), and a camera the table of cameras won't
  stitch, in the table's words, and a camera's pair whose lenses the
  frame lock refuses, by the field (`Refusal::LensesDontLock`), are
  `not_equirect`; a GoPro EAC pair, and an equirect source on a file
  probe takes for one (R4 too, in the EAC pair's words), are `not_yet`
  until M3.18. The window's export, `spherecut render`,
  `frame --project` and agents' `look`, `compare`, `check` and
  `render` each call `source::refusal`, and each but the window
  `source::pair_refusal` once both lenses' decoders open, before any
  frame or job; the window reads its player's lock status from the
  snapshot instead, so its UI thread never reads a track's tables. None
  writes the words again, and the export gives each as
  `cannot_export`. Until the M3.11 review's R1 (2026-12-01) only the
  export compared the lenses' timing: `frame --project`, `look` and
  `compare` stitched a pair it refused, or failed `damaged`, and
  `check` passed it.
- **F052's colour check**, fail-closed, on every export: the file's
  range, matrix, primaries, transfer and chroma location must be what
  its encoder asked for, and one the file doesn't report fails the
  check (`color`, after `rate`).
- **Gated over the whole export**: `bench_export_4k30_from_insv`
  exports the whole 5.7K30 twin of the perf pair and all of the X5's
  clip 8 at 8K30 (966 frames), flat 3840×2160 in H.264 at High through
  VA-API, each at 30 fps or more on the path doctor chose: pending
  odin, and huginn's rows pending huginn. In Tier 1 rung 4 holds the
  library's export of 11.5's fixture and of its moving twin to the
  pair reference, and the window's, `spherecut render`'s and an agent's
  exports to the library's, flat on a side seam and 360, each with its
  `Tune::default()` control; since the M3.11 fix round those
  comparisons are xtask's heavy set, run before every push to main
  rather than in every check (D60's note of 2026-12-01);
  `stitched_export_matches_preview` and `rung4_on_the_hardware_adapter`
  are odin's.
- **M3.11b is open** by K1's Redirect 2 (D52's update of 2026-11-01):
  odin's 8K30 pair decoded at 33.2 fps a lens on Vulkan Video download
  beside the encode, under K1's 36.

What it leaves out, by slice: the decode onto the export's own device
and its gate (M3.11b); proxies (M3.14); Auto's bounds and Auto's
parity (M3.15); the EAC pair (M3.18).

Why: parity with the viewer, and PROMPT.md:77's "always export from
originals": the export stitches what the window shows, through the
project's rig and gains, so the tests can hold all four surfaces to one
reference. Decode is the measured bottleneck (K1), so the path is
chosen from what doctor measured on the machine rather than by codec
alone, and the two decoders share a thread because that won on both
paths on odin. One lens can fill a per-slot lead alone, so the lead
counts pairs; the export ends where the player ends so that what was
seen is what was exported, in the same words. One module of refusals
keeps the four surfaces from drifting apart, as they had (amendment 9
had the window refuse by streams and the rest `not_yet`).

Considered: a thread a lens, section 12's first form (K1 measured
32.0 fps a lens on Vulkan Video download and 14.2 on VA-API's, against
33.2 and 18.5 on one thread); the lead in Ready slots of any stream, as
before, which the fast lens fills alone (kept as the lag test's
control); refusing a pair with a short lens, which the fresh review
replaced with ending at the shorter lens (amendment 1); decoding onto
the export's own device at once, which K1's Redirect 2 leaves to M3.11b
once its decode beside the encode is measured; and applying K3's
levers before odin's row says one is needed.

Revisit if: odin's `bench_export_4k30_from_insv` misses 30 fps on
either row, or its 8K30 row grows past K3's bound (the levers, then
M3.11b); M3.11b's decode onto the export's own device lands (the
decode path and the memory both change); huginn's K4 or K2's export
half fails (M3.11b for huginn); `stitched_export_matches_preview`
misses M2's VA-API floors on clip 1; or M3.15's Auto parity or M3.18's
EAC pair changes what the export reads of a source.

*Updated 2026-12-01 (M3.11's fix round):* what the round changed of the
above, from the fresh review's R1 to R32 (tip 2b841a9). The lock's
refusal moved out of the export into `spherecut_export::source`
(`Refusal::LensesDontLock`, `pair_refusal`), read after both lenses'
decoders open and before any seek or frame, so `frame --project`,
`look`, `compare`, `check` and `render` refuse what the export refuses
(R1), `not_equirect` on all but the export's `cannot_export`; its
words name the field and no longer say "nothing stitches them", and a
lock-refused pair's `next` is to look at the file with `mode` `raw`.
The window reads its snapshot's lock status and refuses only on the
seven fields the export compares, never on `"open"` or `"slots"`
(`lock_refusal`, a unit test with a control); its `never_blocks` case
of a refused pair is a binary of its own
(`crates/app/tests/never_blocks_refused.rs`), since beside
`never_blocks.rs`'s four tests its first pass took 276 to 370 ms
against the 250 ms bound. A test of the lock's refusal against the
lock's own rule covers all seven fields in both lens orders (R13). An
equirect source on a pair is refused by what the file is (R4), the
project create warning follows the refusal (R5), cover art is left out
of the streams counted (R16), and look's, compare's and `frame
--project`'s frames end where the export ends (R6, R27). The moving
twin now moves by turning its rig, about 1° a frame, with no noise
(its file 1,846,221 B, from 7,089,101), so its 360 cell runs in Tier 1
and every twin floor was blessed again from three runs, none under
PLAN's 40 dB and 0.98: `RUNG4_TWIN_FLAT_X264` (43.5, 0.9929) from
46.80 dB and 0.99598, `RUNG4_TWIN_360_X265` (44.5, 0.9932) from 47.62
dB and 0.99625 (R17, R23). A fifth library control, the gains read at
the output frame's clip time in place of the held pair's, runs on the
Auto project trimmed to start a frame and a half in
(`rung4_auto_twin_holds_its_gains_with_its_frame`): 37.84 dB against
the new `RUNG4_AUTO_HELD_FLAT_X264` (42.5, 0.9925), which the passing
cell meets at 45.54 dB and 0.99553 (R11). F046's drop-order test is
held by a token the job owns (R8); a pair's decode report is asserted
against K1's rule (R9); the window's job is held to carry doctor's
decode checks (R10); the decode stage's early end is reached (R14);
F052's colour check has a failing control for each of its five fields
(R15); and `tests/teardown.rs` holds repeated clip and pair exports in
one process to no growth in threads, wgpu devices or open files (12, 1
and 5 throughout), with a control that keeps the job and its decoders,
on software decode and libx264 only. On odin, F095's row of
`bench_export_4k30_vaapi` skips with a `TIER2-SKIP:` line naming
doctor's verdict where Vulkan Video can't decode its clip
(`hevc8-5k7-30fps-noisy-20s`, HEVC Main), after the gate's assert;
`bench_export_4k30_from_insv` measures each run, the warm-up among
them, in a child process of its own (`SPHERECUT_INSV_EXPORT_RUN`, R7);
`rung4_on_the_hardware_adapter` notes each line it judges (R3); and
every VA-API export test notes its file's colour check (H4). Left open,
with no code: the 360 codec by surface (an agent's `set_output` keeps
the project's codec by D51's rule, where the window's follows the
output's kind); compare of a camera's pair file, which compares lens 0
as coded with no word (amendment 10's choice 7 gives it to no slice);
the f32 window of Auto's gains (Q6); the lag test's 20 s file; and the
window viewer's frames during an export on lavapipe (PROGRESS's Known
issues). M3 plan amendment 13 holds the rest.

*Updated 2026-12-01 (M3.11's post round):* the orchestrator settled the
questions the slice left open, and the settlements stand for Pat to
overrule (M3 plan amendment 13). The 360 codec by surface stays as
above, and M3.21's review looks at it again. F095's row stays a skip
with `TIER2-SKIP` where doctor finds no Vulkan Video decode of HEVC; the
insv rows keep every number from the child runs; and
`SPHERECUT_INSV_EXPORT_RUN` stays a documented test-only child variable.
Export's dev-dependency on playback for R13's oracle (`lock::differs`)
stays, a test-only edge. Agents' `check` and `render` keep opening both
lenses' decoders to read the lock's refusal, uncached until an agent's
loop shows the cost: measured once on `InsvSpec::small()`'s project, the
read is about 25 ms of a warm `check`'s 35 to 41 ms in the dev profile.
The teardown test gets no resident-memory reading now, and the teardown
of the hardware decode and encode devices (VA-API, Vulkan Video
download) goes to M3.17's hardware pass as a Tier 2h row. In the same
round the window's `never_blocks` case of a camera file, opened and then
treated as equirect and stitched again, became a binary of its own too
(`crates/app/tests/never_blocks_camera.rs`; D70 lists it under
`never_blocks.rs`, where it was until then), since beside that binary's
three other tests its steps took up to 279 ms against the 250 ms bound;
and the app's rung 5 copy of D32's other-driver rule counts whole steps
at 4.5/255, as the export's does.

*Updated 2026-12-03 by D72 (M3.15):* "Auto's bounds and Auto's parity
(M3.15)" and "M3.15's Auto parity" (above) have come. The parity is held
by `rung4_auto_twin_matches_its_zero_phase_track` in export's
`tests/stitched.rs`: an export of a zero-phase Auto track on 11.5's
still fixture against that track's reference, 3.81 dB and 0.00338
above its floor, with a causal filter's track as its control, which
misses by 4.80 dB. The bound is ln 16 in `validate`, so the f32 window of
Auto's gains (Q6, above) is closed: a stored track's gains stay within
0.25 to 4, and no gain reaches the shader as infinite (the NaN path on
RADV is unreached and untested). What the export reads of a source is
unchanged.
The analysis's Rule B skip, asked for again after each target since
M3.15's fix round (`VideoRequest::rearm_skip`), is the analysis's
alone: the export's and playback's requests leave it `None`, the
default, so what the export decodes is as before.

*Updated 2026-12-04 by D71 (M3.14):* an export with proxies on reads the
master: `an_export_with_proxies_on_decodes_the_master` (the app's
`tests/proxy.rs`, W4) holds the window's export under the proxy to the
library's luma byte for byte on 30 frames, with a master at the LRV's
side as its control, 38.93 dB and 0.98403 against the 45 dB and 0.9937
floor. So "never its LRV (D71: never for export)" and "proxies (M3.14)"
above hold, and what the export reads of a source is unchanged.
Since 2026-12-10 the test runs in xtask's heavy set (D60), before
merges only, by Pat's choice of 2026-12-04 ("Yes, run it before merges
only"): `tests/proxy.rs` takes about 26 s against the LRV row's 5 s.

## D70. The viewer and the Stitch pane: a camera's pair stitched by default, its lenses one toggle away, each change one undo step

*2026-11-29, M3.10, with its fix round's changes of 2026-11-30 (the
M3.10 review's R numbers, below). From `docs/design/m3-plan.md`
sections 13.1 to 13.3 and 13.5, its D70 (section 23) and amendments 5,
6, 9 and 10; the plan's amendment 12 records what M3.10 settled.
Updates D40, D54, D55 and D67, whose notes of this date say what
changed in each. The plan's row lists D70 under M3.0, M3.10 and M3.13:
M3.0 built the dropped-project fix (below), and 13.4's Alt-drag, Measure
seam and Estimate distance are M3.13's.*

What, as `crates/app` has it:

- **A camera's pair is stitched by default.** Its two lenses open as a
  locked pair (D67), and the viewer shows them stitched through the
  project's rig whenever `AppState::stitched` holds: the probe has
  answered for the file the player holds, the built-in table stitches
  its camera, the media's source is a dual fisheye with a rig built
  (`Doc.rig`, which `Doc::sync_rig` builds again only when the source,
  the tune in use or the lenses' sides change, counting each build in
  `rig_rev`), the pair is open in the source's order (each stream, by
  its place in the open, the track the rig's blocks read at that place:
  `Rig::build`'s tracks are places in the source's `tracks`, so lenses
  open in another order show as lenses, never each through the other's
  calibration; R2), the lock is `Locked`, and View ▸ Raw lenses is off.
  The viewer's `DrawKey` is `{slots, frames, view, filter, debug, rig_rev}`,
  both lenses by track (a stream of its own repeats its slot and frame,
  `DrawKey::one`), so a tune change redraws. Each pass packs the rig
  once for the very slots it shows (`render::rig::pack`, under the
  source's gains at that clip time), and the viewer and the overview
  draw that one uniform through `SourceRef::Rig`. A pass without both
  lenses at one clip time paints the placeholder, never one lens or two
  times as one picture (`pass_picture`'s guard, held by a pass handed
  a pair of two clip times under a snapshot still locked, with the
  guard taken out by `controls.pair_of_two_times` as its control: R1).
  The packer's refusal raises the Rig notice in its words and the
  `Lenses` notice (`LENSES_RIG`), as the builder's refusal does, and
  lets the doc's rig go, so the file shows as its lenses until the rig
  is replaced (R6). The overlay's decode line gives a locked pair's
  decode a lens ("track 0 6.0 ms p95 9.0   track 1 …", playback's
  `PerfStats::decode_of` by the player's stream), where it gives any
  other open's streams together (R39).
- **Raw lenses is one toggle away.** View ▸ Raw lenses, offered while
  the player holds a pair, is a view setting of the session: it carries
  from file to file, is never saved, has no settings key, and makes no
  edit and no notice. It shows the pair as its lenses, the raw view of
  D40, with each lens's 90° and θ_max circles drawn over it
  (`viewer::lens_circles`, from the rig).
- **Shown as lenses, with a notice that says why**, wherever the pair
  isn't stitched: a camera the table doesn't stitch (`Unstitchable`, in
  the table's own words whole: amendment 9's `stitchable: false`, 5.3),
  a file without a calibration a stitch reads (`NoCalibration`), a
  source `validate` refuses at the default tune (`NoCalibration`
  carrying its words), a lock refused (below), a rig the builder or the
  packer refuses (`Rig`), a project that treats the file as one
  picture, and a project whose source is a camera's EAC pair, which the
  window doesn't stitch (`LENSES_EAC_PAIR`, R26). Each such file but a
  refused lock's also has a `Lenses` notice whose impact is its reason
  (the `LENSES_` words of `notices.rs`), taken down when the reason
  lapses but for the rig's (`LENSES_RIG`), which stays until a rig is
  built. A refused lock's `LockRefused` notice itself says the file is
  shown as its lenses, and raises no `Lenses` notice of its own (one
  the open raised for another reason stays beside it, such as
  `LENSES_NO_CAMERA` for a two-lens file that names no camera, as
  `raw.rs`'s Matroska pair has). While the lock is still pending the raw view is chosen,
  but nothing of the pair is drawn and no notice is raised (M3 plan
  section 9; R6).
- **What project a camera's file gets** (against D54, which gave a file
  in the raw view no project until M3 stitched it). The making job
  (`source::make`, beside the fingerprint, through media's
  `camera_source`, so the trailer is never read on the UI thread) gives
  a file whose calibration reads and whose source `validate` takes an
  untitled project whose media is that dual fisheye: the table's
  geometry with the generation the file names, `Tune::default()`, gains
  off, front track 0, with the "geometry provisional" note under a
  provisional row. A file without a calibration, one whose source is
  refused, and one of a camera the table doesn't stitch get no project:
  their notice and `Lenses`, shown as lenses. A two-lens file that names
  no camera gets `Lenses` alone ("the file names no camera whose lenses
  Spherecut stitches") and no project. A camera's file whose first lens
  can't be opened gets no project either, since the media would be that
  lens's: the making ends there, the failed open's notice and the lock's
  refusal (`"open"`) saying why, where it waited for that lens for good
  before (R5); a refusal alone, from the other lens or on another field,
  never ends it, and a second lens that fails still makes the first
  lens's project. A file of one stream makes its untitled project as
  before.
- **The dropped project** (13.1). Before M3.0 an agent-made `.insv`
  project opened in the window was dropped: the project's video opened
  on one stream, the probe found two lenses, and the raw view's reopen
  let the doc go. M3.0 kept the doc and showed its raw view inside the
  project (`an_agent_made_insv_project_stays_open`, which first failed on
  main). Now such a project shows stitched where its media's source is a
  dual fisheye (as agents' `project create` makes one of a calibrated
  file since M3.9) that can be stitched, its pair reopened locked on the
  project's own tracks, in the order its source names them, with no
  reopen of the probe's (the probe's lenses and the source's tracks are
  compared as sets: a source naming tracks `[1, 0]`, which `validate`
  takes, opens as `[1, 0]` and is stitched with each block on its own
  lens, R2); where the source is equirect, its lenses with the
  `StitchIt` notice ("The camera's lenses can be stitched") and its
  button. A project whose tracks are other streams than the probe's
  lenses is kept, the file reopened locked on the probe's lenses, with
  `LENSES_OTHER_TRACKS`. A project of a camera the table doesn't
  stitch, which agents' `project create` still makes a dual fisheye
  (`camera_source` reads no refusal: plan amendment 11), is kept and
  shown as its lenses, with the `Unstitchable` notice in the table's
  words and `LENSES_UNSTITCHABLE`, as the bare file is
  (`an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words`).
- **One-click source edits**, each one `set_source` and one undo step
  under its label (`source.rs`): **Stitch it** (`STITCH_IT`, the notice's
  button) gives an equirect media of a camera's file the camera's
  source, `camera_source`'s on a job, and changes nothing where the file
  has no calibration, is refused or isn't stitched, saying so; **Treat
  as equirect** (`TREAT_AS_EQUIRECT`, in the Edit menu for any media
  whose source isn't equirect) makes it one picture, its lenses shown
  with `LENSES_EQUIRECT`; and 11.4's table geometry, offered where the
  table supersedes the stored provisional geometry (media's
  `superseded_by_table`) by the `GeometrySuperseded` notice's **Use it**
  and by the pane's button (**Use measured geometry** for a settled
  entry, **Use the table's geometry** otherwise, never "measured" or
  "newer" of a guess), recorded as "Lens geometry measured" or "Lens
  geometry replaced by the table's". A refusal of `validate`'s is the
  edit's "not done" notice in its words, the project unchanged.
- **The stitched overview** (13.2, D55). A pair shown stitched has
  itself stitched as the Sphere pane's thumbnail, through the same
  packed rig, never narrower than `STITCHED_MIN_PX` (160) physical
  pixels, a pane narrower than that clipping it; over it, the band where
  both lenses weigh, shaded, and each lens's axis ringed, from the rig
  (`overview::rig_marks`: each lens's edge on the parallax-corrected ray
  at `band_centre + feather_at`, every 2° of azimuth round lens A's
  axis), made again only when `rig_rev` changes. Two changes of means
  from the plan's words: the band and the axes are painted by egui's
  painter from the rig, where 13.2 drew `DebugMode::Weights` (debug 6) at
  low alpha into the thumbnail; and amendment 5's 160 px is met by the
  thumbnail's size, drawn 1:1, where the amendment rendered at 160 px or
  more and scaled down. A file shown as its lenses has no thumbnail.
- **The Stitch pane** (13.3, `stitch.rs`, the lower tab row's third
  tab; a layout saved before it gets it beside Curves and Sphere). Its
  geometry's status and evidence are read-only, as the source holds
  them (the word from `status_word` of the stored status, never typed
  in: R14), with **Swap lenses** (`set_source` with the binding
  flipped, status `user`) and the table's button. The conventions
  (binding, canvas map, the stored angles' Euler axes, order, signs and
  roll offset, turn axis, translation, upright, generation and V6
  reading, the last only under V6) sit behind **Advanced**, closed by
  default, as switches, each a choice of the type's own values and one
  `set_source` with status `user` and evidence naming the switch; a
  fitted canvas map or fitted extrinsics are shown read-only, as a line
  under Advanced's grid that wraps at the pane's visible width, down to
  egui_tiles' least tile of 32 points (in the grid it ran on one line
  past the pane's edge: R7), and under fitted extrinsics the turn axis
  and the translation, which they don't read, are shown disabled.
  **Lens A**
  and **Lens B** are calibration blocks 0 and
  1, the track in each heading ("Lens A, track 1" under a reversed
  binding), never front and back: each lens's yaw, pitch and roll (°),
  centre x and y (canvas px), radius (%) and FOV (twice its θ_max, °),
  within core's bounds. **Seam**: its width (twice the feather, °), the
  distance as a slider linear in q from 0 to 3.34 m⁻¹ and in metres
  with ∞, each lens's band where the rig makes it other than the width
  (F025, amendment 10), and the seam view (none, the weights, the
  difference), which sets the viewer's debug mode and is a view setting
  like Raw lenses. The band is its least and greatest width round the
  seam (`band_range`, arithmetic on the rig's fields: "Band about lens
  A: 9.43° to 10.57°", with "none at some azimuths (a hard switch)"
  where the least is 0), since a tilt between the lenses' axes, the
  X5's stored 0.57° or a yaw or pitch in the tune, widens the band on
  one side of the seam and narrows it on the other: h_0 + h_1, the one
  figure M3.10 first showed, holds only where the axes are opposite
  (R3; at lens B yawed 8° with a 4° seam the weights' band runs from 0
  to 11.45°, where that figure was 4.00°). Each number is the
  Inspector's `number()`: while held it previews on a clone through
  core's `Gesture`, the rig built from the previewed tune (the picture
  follows), a refused value keeping the last preview and showing
  `validate`'s words by its control (R13); on release it is one
  `set_stitch` of the whole tune through `AppState::edit`. A change held
  when the Stitch tab goes behind another is kept, as one step of that
  field, by a pointer's click on the other tab or an assistive
  technology's alike: a number that loses the focus is let go of
  (`let_go_unless_drawn`, R33). With no pair the pane shows one line
  that says why. It reads no file, and the table's geometry is the
  built-in table's.
- **The lock's notices** (amendment 6; D67). The app now gives the
  player's `LockRefused` and `LensShort` notices, where it passed them
  over. `LockRefused` is "The lenses can't be played as pairs", with
  words of its own for each of `playback::lock::field`'s names (the
  slot floor's `slots` giving the GPU memory notice's advice, a failed
  member's `open` its own, "timing" each case the player refuses on it,
  a fragmented MP4 and tables that couldn't be read among them: R32)
  and "shown as its lenses". `LensShort` says which lens has how many
  fewer frames ("Track 1" until a rig names the block, then the block's
  letter with the track: "Lens A, track 1" for a short track 1 under
  the X5 row's Reversed binding, "Lens B, track 1" after Swap lenses,
  reworded at once: R31) and that the pair ends at its last. Each event
  is held with the open it came in and judged by the first fresh
  snapshot (`judge_lock_events`): one from a file since closed is
  dropped, and one the status no longer bears out isn't said, a
  `LensShort` of a pair no longer locked among them (R30). "Once" is
  one banner drawn: a kind's notice replaces the last of its kind
  (R27).
- **D77 holds.** The viewer projects into its own `LinearTarget`, the
  overview into its own texture, and the pane draws widgets alone:
  nothing renders into a slot's plane.

**The smoke run and `gui_smoke`** (D40's note). Two hidden flags, each
only with `--smoke`: `--smoke-raw-lenses` turns View ▸ Raw lenses on
from the run's first pass, and `--smoke-yaw DEG` turns the first
orientation key's view by DEG of yaw once the file has opened, as one
"Turn the view" step, the run starting once that view is painted; a
run that can't turn it (no project, no key, a key that aims) plays
unturned with a warning. A camera's file waits, within the first
frame's 60 s, until nothing of its open is pending (the project, where
the file gets one), the pair is locked or refused, and the picture that
will play is painted: the pair stitched, or shown as its lenses with
Raw lenses asked or a notice that says why (R35). The
document's result gains `stitched` (true only when every pass from the
one the run began to play in to its last showed the pair stitched),
`streams[].decode_ms` (each stream's own decode times) and in `asked`
`raw_lenses` and `yaw`; `pair_resyncs` is counted from the cache's own
count at the run's start. `gui_smoke` plays the X5 raw view's run with
`--smoke-raw-lenses` and adds clip 8 (`tripod_seam`) stitched with
`--smoke-yaw 90`, under the raw view's pair gates (locked, 0 unpaired,
0 resyncs, drops counted as pairs) and its own: `stitched` true, at
least 99 % of the UI frames expected presented and, after the first
second, each pass's own work at a p99 under one refresh period, the
interval's p99 at every clip's 1.5 periods (`judge_stitched`): the plan's
"UI p99 within refresh" as D53 reads the same words, the interval under
vsync being the period itself (the M3.10 review's R4; no 60 Hz UI p99 in
the hw-reports is at or under one period, the lowest 17.0 ms). The
document's settled part gains `ui.work` for it. The yaw
is 90° because the default view looks down the lens at its centre, so
the seam lies 90° to either side and no default view shows it.

Tested (kittest on lavapipe, `crates/app/tests`; within 1 LSB means
every channel of every pixel of the viewer's rect):

- `stitch.rs`: a camera's file opens stitched or as its lenses and
  says why, an unstitchable camera's file with the table's words, Stitch
  it and Treat as equirect one undo step each, a superseded geometry
  offered and taken only by an edit, a file whose streams all failed, a
  pair named in the other order stitched in that order (R2: within 1 LSB
  of the still renderer of the pair by the source's tracks; its control,
  the file's order through the same rig, 197,530 of 693 × 286 px off),
  a camera whose first lens can't be opened ending its making (R5: its
  controls the second lens refused, and a refusal while the first lens
  is held at a gate, which must still be making); the viewer's pair on
  the small file within 1 LSB of `StillRenderer` for the lens the
  default view sees (block 1 on track 0's slot under its gain: no pixel
  of that view blends, so the other lens's slot and gain are held by
  rung 5 and the Auto gains' test, which turn onto the seam, and by the
  overview's equirect; R12), the packer's refusal raising both
  notices, a changed tune or gain redrawn and Raw lenses' circles, the
  overview at 160 px or more, each lock refusal's words, a last file's
  events kept off the next, a short lens said once (one banner drawn,
  R27) and lettered again after Swap lenses (R31), the slot floor's
  refusal never drawing a pair apart (a paused pass handed the pair on
  screen with lens 1 a frame later, under a snapshot still locked, paints
  no pair of two times; its control, the guard taken out, does: R1),
  the notices in a 960 × 600 window. Rung 5
  (`the_viewer_matches_the_still_renderer_on_the_stitch_fixture`): 11.5's
  fixture's fixed project opened, paused on its first frame with the
  first key's view turned 90° in yaw onto the seam, the viewer's
  693 × 338 rect, 7,561 of whose pixels blend, is the test's own
  `StillRenderer` reference of synth's truth within 1 LSB (0 past it, the
  largest 0 LSB); its control, the rig built with `Tune::default()`
  (`controls.default_tune`), misses (64,520 past 1 LSB, the largest 111
  LSB), and fails D32's other-driver rule too (26.95 dB, SSIM 0.89072),
  which the tuned picture passes, so that the rule's hardware run is
  known to bite. The Auto gains' twin follows its gains frame by frame
  (0 LSB on its first and last frames; the first frame's gains on the
  last, 219,960 past 1 LSB). `rung5_on_the_hardware_adapter`, Tier 2h,
  is rung 7's rung 5: the same window on the hardware adapter, against
  that adapter's still within 1 LSB and against lavapipe's by the
  other-driver rule, the control failing both.
- `stitch_pane.rs`: the pane's geometry is the source's and each button
  one step (the status line read after Swap lenses, R14; a switch that
  changes a second field, or keeps the stored status, failing the
  one-field check at its own arm, R15; fitted extrinsics shown with no
  Euler switch and the turn axis and translation disabled, and a V6
  file's reading switch listing all 21 of `V6Reading::all()`, R7); a
  lens's number edits only its lens in one undo step and bumps
  `rig_rev`, and a seam held at a width `validate` refuses keeps the
  last preview and shows the refusal's words (R13); the seam width,
  distance and seam view are the rig's, and each band's ends are the
  least and greatest of a sweep of `Rig::weights` on tilted tunes as on
  untilted ones (R3); the pane's line with no pair; the pane in a 960 ×
  600 window, each control and the fitted words inside the pane once
  scrolled to, its controls failing that check in a column narrowed by
  the divider (R16, R7); and its edits reach the picture, on 11.5's
  fixture turned onto the seam (a change held while another lower tab
  comes forward, by a pointer's click or an AccessKit click, is kept as
  one step, R33;
  lens B's yaw raised 1° is one step that changes the picture only where
  lens B weighs, and its undo gives the first back byte for byte; Swap
  lenses is the still renderer's picture of synth's truth under the
  other binding within 1 LSB; each seam view is the still renderer's in
  its debug mode), each check with its control.
- `source.rs` (the builders, one edit each that undoes to the very
  source, and the rig rebuilt only on a change), `never_blocks.rs` (a
  camera file opened, and the pane held and Swap lenses taken with a
  pair locked, with no step past 250 ms and no read on the marked UI
  thread, its control the trailer read panicking there), `agents.rs`
  (the dropped project, stitched), `raw.rs` and `smoke.rs` (the run
  stitched at a yaw of 90 and as raw lenses; a run that leaves the
  stitch part way, View ▸ Raw lenses on for three passes, reads
  `stitched` false, R20; an MP4 pair at `--smoke-yaw 90` plays with its
  one warning, R21); `source.rs`'s builders each saved and loaded back
  equal (R28); and `tier2_gui.rs`'s `the_gates_fail_what_they_say`, a
  planted document for each stitched gate.

Why: a camera's file is what Pat opens, and its lenses side by side
were the stand-in until M3 stitched them (D40, D54): with the X5's row
stitchable, the default is the stitched picture, and the lenses are a
check one toggle away, not a mode. Raw lenses changes no project, so it
can't touch an export, an agent's view or a save, as the overlay can't.
Showing a file as its lenses with a notice that says why, rather than a
guess, keeps a refusal visible (5.3). The geometry's conventions are
for take 14 to settle, not for the eye (the plan's D70 row: tuning by
eye alone is guesswork), so they sit behind Advanced, closed by
default, as switches (each one `set_source` with status `user`) rather
than numbers to tune, and the numbers a person tunes are the lenses'
and the seam's, each
through the Inspector's preview and one step, so that a drag never
leaves a half-made edit and what the tests measure is the number the
pane shows. The stitched overview shows where the seam runs on the
sphere without a second decode or pass.

Considered: Raw lenses as a project setting or an edit, which would
put a view's choice into a saved file and undo; giving a refused or
uncalibrated camera's file a project anyway, as agents' `project
create` does (amendment 11), which would leave the window a project
of lenses it has nothing to reframe in; painting 13.2's weights debug
mode into the thumbnail, a second draw a pass where the painter's mesh
draws the rig's own band at LOD 0; the Stitch pane's numbers as a
dialog applied at once, with no preview.

Revisit if: M3.12's takes 14 and 15 settle the X5's row (the pane's
lenses then gain front and back names); M3.13 adds Alt-drag, Measure
seam and Estimate distance, and M3.15 and M3.16 the pane's Exposure and
Profile lines; M3.11's stitched export replaces the export window's
refusal ("Stitched export arrives with M3.11"); odin's `gui_smoke`
stitched run misses 99 % presented or its passes' own work at a p99
under one refresh period; Pat reads "UI p99 within refresh" by its
letter, the interval's p99 under one period, which no 60 Hz run in the
hw-reports meets; or a user needs Raw lenses kept from one session to
the next.

*Updated 2026-11-30 by D69 (M3.11):* "M3.11's stitched export replaces
the export window's refusal" has come: the window's export of a
camera's pair exports it stitched by the project's source, as
`spherecut render` and agents' `render` do, and the refusal ("Stitched
export arrives with M3.11") is gone; what it still refuses, it refuses
in `spherecut_export::source`'s words (D69). The window passes doctor's
decode checks to its exports, so a pair decodes on K1's path there
too, and `the_smoke_run_exports_a_camera_file_stitched` exports
`insv_small` flat at a yaw of 90 from the smoke run.

*Updated 2026-12-01 (M3.11's post round):* the `never_blocks.rs` case
above of a camera file opened, then treated as equirect and stitched
again, is a binary of its own, `crates/app/tests/never_blocks_camera.rs`,
with its 250 ms bound and its control (the trailer read panicking on
the marked UI thread) as they were: beside that binary's three other
tests, F046's export across its end among them, its steps took up to
279 ms, and alone they take 86.7 to 120.8 ms over 10 runs (D69's note
of the same date). `never_blocks.rs` keeps the pane held and Swap
lenses taken with a pair locked.

*Updated 2026-12-01 (M3.13):* what D70's row lists under M3.13 is
built (`crates/app/src/fine_tune.rs`). An Alt-press within 8° of the
seam's plane, where lens B sees the point, starts a seam drag; an
Alt-press elsewhere is the ordinary look drag. Each move solves the
view that would carry the press's direction under the pointer
(`grab::solve_free`, as the look drag does) and turns lens B by that
turn in the rig's frame through `Rig::turned_tune`, its angles held to
±15° (`bounds::YPR_DEG`); Shift+Alt's vertical drag sets q instead,
0.005 m⁻¹ a point, up nearer, within `bounds::Q_PER_M`. Each drag
previews on a clone of the project through core's `Gesture`, as the
Stitch pane's numbers do, and is one `set_stitch` on release, one undo
step, "Drag lens B at the seam" or "Drag distance";
Escape, a lost drag, play, a seek or a step cancels it and keeps
nothing. Measure seam is a job on the viewer's shown slots: a
`render::still::SlotStrips` of its own at `seam::tier_for`'s strips
draws the pair's strips from the slots on screen, reads them back on a
worker, and `seam::read` gives the pane its line and its hint in the
reading's words ("Mostly roll: drag lens B along the seam"); its answer
is dropped when the project, the media, the rig or the frames on screen
change. Estimate distance is a job with its own pace
(`AppState::estimate_pace`; D56's note of this date): it decodes the
master's two tracks in software from the keyframe before t − 1 s to
t + 1 s, fits 5 of those frames (`seam::fit::distance::sector_q`), and
ends in one `set_stitch` labelled "Estimate distance", q clamped to
`bounds::Q_PER_M` with "clamped from" in its line where it was; a tune
changed while it ran drops it ("The tune changed while it ran: press it
again"), and Cancel ends it before its next frame, decoded or fitted,
or once the fit's solve in hand returns: the decode stands aside while
the viewer plays, the fit doesn't (D56's note of this date). 13.4's
"1440×128" target and its "DEBUG 4 and 5" are superseded by amendment 5
and the tier: Measure seam draws `StripSpec`'s grid at Tier 1 or Tier 2
as the source's scale chooses, never a 1440 × 128 target, and not the
view's debug modes 4 and 5: the strip pass takes `DebugMode::Lens0` and
`Lens1` only to pick the block whose strip it draws, in linear light at
unit gain (D65's note of this date). The Revisit's "M3.13 adds
Alt-drag, Measure seam and Estimate distance" has come; `crates/app/tests/fine_tune.rs`'s
`fine_tune_end_to_end_on_one_fixture` holds the three on one fixture,
with look's mode seam reading the same roll.

*Updated 2026-12-02 (M3.13's fix round):* `sector_q` measures about the
q it unwraps at, not about 0: each sector's q is that q and its change
against the field a scene at that q shows all round (`fine`'s
`Scene::SectorsAbout`; stage F's `Scene::Sectors` is as it was), and it
unwraps again at its own answer, 4 more times at most, asking `stopped`
before each frame. It takes an answer only once it lies within 0.02 m⁻¹
of the q it was unwrapped at and its bins' median residual is within
8.6's 1.5 px floor, and refuses otherwise: `PastReach` ("no one
distance lines the seam up within this estimate's reach of the q
0.500/m set now (about ±1/m): if Measure seam names a turn of lens B,
Alt-drag lens B to take it out; if not, set the distance by hand, with
Shift+Alt-drag or the Distance field, until the seam nearly lines up;
then press again"), or `TooFewSectors`, whose words now name that reach
too. A press from a rig q above about 1.72 m⁻¹ no longer measures none
of the sectors, and a scene far from the rig's q is refused rather than
answered with a q between the two: on the near fixtures every scene
less than 1 m⁻¹ from the rig's q was found, and no cell of
`crates/render/tests/fine_tune.rs`' grid of 30 answers wrongly, where
one unwrap, as it was, answers 6 of them wrongly. Each sector stays
within `Q_BOUNDS`' −1 to 3, so Estimate distance never sets q above
3.0; `Distance::at_bound` says when it is at 3, and the Stitch pane's
line then says so ("Distance 0.33 m (q 3.000/m, the fit's nearest: the
scene may be nearer) from 5 frames"). Clip 8 gives 0.506 at 1 s and refuses at 6, 8,
16.116, 24 and 26 s with 7 of 24 sectors, as it did. The rig is held
whole, so Estimate distance needs the seam otherwise lined up within
about that floor: a turn of lens B that no q explains leaves the right
q's bins out of line along the seam, and the press is refused, which is
why `PastReach`'s words name the turn beside the reach. On the 1.5 m
fixture from q 0.2, lens B rolled 0.05° was answered (1.495 px left)
and 0.06° refused (1.789 px), and yawed or pitched 0.5° answered and 1°
refused, each refused press having settled on the right q. The window's
synthetic camera file `insv_small`, drawn under the placeholder
conventions and opened under the X5 row, is such a seam: Estimate
distance refuses there, where one unwrap set ∞ ("clamped from
-0.010/m"), so the stand-aside test, which pressed on a 10 s file of
its spec, now presses on a project of the 1.5 m scene at its size.

*Updated 2026-12-02 (M3.13's fix round, the Stitch pane's jobs):*
Estimate distance's answer is taken only while the source as stored
and the tune being changed are as they were at the press, beside the
generation, the media and the rig's revision. The rig's revision moves
only when the pass builds the rig again, after the answer is polled, so
an edit or a Ctrl+Z in the pass before the answer landed was written
over. A dropped answer now says "The stitch changed while it ran: press
it again", where the note of 2026-12-01 quotes "The tune changed…":
gains, geometry or sides drop it too. Measure seam's button is
disabled while the viewer plays, "Pause to measure the seam" its hover
text and AccessKit description: it reads the two frames on screen, and
its reading went as soon as they moved, with nothing said. Estimate
distance stays pressable while the viewer plays, and waits. Neither
disabled button's words name the other any more: both say "Needs the
pair stitched in the viewer" where both said "Measure seam needs…".
The estimate's line is marked "(undone)" while the step it made is
undone, and shown as it was once that step is redone; it was shown
unmarked until the next press. Each pass looks for that step in the
history, so that a step the history lets go from its bottom (past its
1,000 steps, oldest first) is still known as done, and one undone and
replaced by an edit stays undone. Its error is typed
(`fine_tune::EstimateError`: the fit's `DistanceError`, Cancel, or why
the frames couldn't be read), so that the timing of clip 8 records the
fit's refusal there instead of failing on it.

*Updated 2026-12-02 (M3.13's fix round, the seam drag):* a seam drag is
one step of its own, after any change of the view's. A zoom (+, =, −,
the wheel or a pinch) waits `reframe::SETTLE`, 400 ms, before it is
kept as key edits, and a seam drag pressed in that time used to let it
commit mid-drag, which let the drag go unkept: "+" then an Alt drag on
the seam gave "Reframe" alone, lens B as it was. The press on the seam
now stops a projection switch where it is and keeps a change under way
at once, "Reframe", before the drag's step; and while a seam drag is up
the view holds still (`AppState::view_held`), one rule for every input
that changes it without a click: the view keys R, +, =, −, 1, 2 and 3
and the wheel and a pinch over the viewer do nothing, since each move
is solved under the view the press saw. A change under way isn't kept
until the drag ends. Play, a seek, a step, an edit and Escape end the
drag as before. A turn drag let go where it was pressed records nothing:
a move whose turn is under 1e-9 rad previews the press's tune, where
the turn's rounding had left lens B's angles some 1e-15° off and the
release kept that as a step.

*Updated 2026-12-02 (M3.13's fix round, the pane rendered):* the pane's
numbers write a value that rounds to zero as "0.00", never "-0.00":
lens B's pitch after an Alt drag up the seam, −1.8e-16°, read "-0.00°".
And egui's own fonts have no glyph for the "⁻" of core's "m⁻¹", which
the bound on q and the coverage rule write: the pane's refusal line, an
edit's "not done" notice and the "This project can't be opened" notice
of a project file left with q past its bound showed a box there. The
window writes the unit "/m", as the estimate's line already did
(`stitch::drawable`, `stitch::PER_METRE`); core's words are as they
were. The Distance
slider draws no value or unit, so it showed none.

*Updated 2026-12-02 by D73 (M3.16):* "M3.16 the pane's ... Profile
line" has come. In the pair branch, after the Seam line's Measure seam
and Estimate distance (M3.13's `fine_tune::rows_ui`), the pane ends
with "Profile: <name>" ("none" with no profile), Apply… (13.3's "Apply
▾": egui's bundled fonts have no ▾, and kittest refuses a missing
glyph), Save profile as… and Use for this camera, inside 960 × 600
(`the_pane_fits_a_960_by_600_window` lists 39 controls, these three
last). Apply… lists the camera's stitch profiles on a job ("Reading
profiles…"), a corrupt one disabled with its error as its hover, and
applies one as one undo step, "Apply profile <name>"; Save profile as…
opens "Save stitch profile", a taken name asking "A profile of that
name exists. Replace it?", its name read-only while a save runs; Use
for this camera marks the profile last saved or applied (an applied one
while the project still has it) the serial's default, under an Info
notice "This camera's default stitch profile is now <name>" (a save
raises none), and is disabled with no such profile ("Save or apply a
profile first", or "Open Apply… to find this project's stitch profile
among the camera's" while the project names one no listing has found
yet). A new project of that camera's file opens with the default as its
clean first step under the notice "Opened with this camera's stitch
profile <name>", whose Undo takes it back while that step is the top
one (the Edit menu's Undo after later steps). A listing whose job ended
without an answer says so in the menu. Each disabled button says why in
its AccessKit description, as M3.13's rows do: no configuration folder
or a smoke run, or a camera with no stitch profile folder. Every
profile read or write runs on a job: a profile job, or the making job
for a new project's default; D73 has the rest. M3.15's Exposure line is
still to come, between Estimate distance and the Profile line.

*Updated 2026-12-03 by D72 (M3.15):* "M3.15 ... the pane's Exposure
... line" has come, between Estimate distance's rows and the Profile
line, inside 960 × 600 (`the_pane_fits_a_960_by_600_window` holds it in
each of its states, wrapping at the pane's width). It reads "Exposure:"
with Off, Fixed and Auto as radio buttons and "lens B / lens A: red
1.050, green 1.000, blue 0.952"; Fixed adds Match now (one step, "Match
now"), a stale Auto track "Measured under another stitch: used until it
is analysed again" and Analyse, and a running analysis "Analysing the
exposure… d of t samples" (or "Waiting while the viewer plays") with
Cancel, then one step, "Exposure match". Each change is one undo step,
as this entry has every change of the pane. D72 has the rest.
In M3.15's fix round: opening a saved project arms no quiet rerun,
so a stale track there is used until Analyse is pressed
(`exposure::loaded`, from `poll_loading`); Match now's answer past ln
16 records nothing and the pane shows validate's words under the
Exposure line; and "Waiting while the viewer plays" reads the viewer's
state, not the pace's (D56's note of this date).

## D71. LRV proxies: a camera's LRV played as two halves of its one stream, on the master's frames, never for export or agents

*2026-12-04, M3.14. From `docs/design/m3-plan.md` section 15, its D71
(section 23), 5.4's companions, 9's fallback offer and 13.5's jobs.
Updates D25, D31, D40, D67, D69, D72 and D77, whose notes of this date
say what changed in each; builds on D67.*

What, as `crates/media`, `crates/render`, `crates/playback` and
`crates/app` have it:

- **Paired by name and record 4's bytes.** The LRV is the file media's
  `camera::companion_path` names beside a master, and it plays only
  when `camera::verify_companion` finds the two files' exposure records
  alike (`proxy::Found::Verified`). An LRV paired by name only
  (`Found::NameOnly`) is not played (open question 2, as M3.15's
  `lrv_of` requires of the LRV it analyses): a `ProxyMissing` notice,
  "No proxy for this file", says "{name} isn't verified as its copy:
  {why}; the master plays", and the master plays. One missing ("isn't
  beside it") says so, as a note, only when the proxies are turned on
  (`proxy::asked`, from the View toggle, the Settings row or Restore
  defaults turning them on from Off); one unfit (`proxy::fit`: its
  picture not two halves side by side, its half odd, its rate not the
  master's over 1, 2 or 4, its count not that rule's, read from the
  tracks' tables, or "its master has no frames") warns either way, in
  words of its own. The master's count is the fewer of its two lenses'
  (`media::lrv::master_frames`, as M3.15's `read_master` takes it,
  held at 966 and 965 both ways round by
  `a_masters_frames_are_its_fewer_lenses`).
  `look_finds_missing_name_only_unfit_and_verified` holds each answer
  on synth's fixtures (Missing, NameOnly, Unfit at 89.91 against 29.97
  and for a master whose lens 1 is a frame short, Verified at r 1 and
  r 2, Lone verified and not), with the verified and fitting fixtures
  as its controls; the lens-short row rules out a count read from lens
  0 alone. Restore defaults asks for the lookup when it turns the
  proxies on, as the row and the toggle do
  (`restore_defaults_says_what_the_lookup_found`).
- **Found in the Info pane's probe job.** `proxy::look` runs on the
  Info pane's probe job (`panes.rs`), between the probe and its text,
  which already runs off the UI thread and already reads the trailer
  (media's `probe.rs`, `camera::read`), so the toggle's reopen reads
  nothing. This departs from the five passages of the plan that name
  the player's `OpenJob` or open job (15 at 4704-4706, 5.1 at
  3345-3348, 11.1 at 4443-4445, 13.5 at 4658-4661 and Appendix B at
  5225): the player's open would read the trailer again at each open
  and each toggle, and record 4's read would enter playback, which
  needs nothing of it but `LockSpec.columns` (open question 1). The
  probe job joins the callers of camera's readers (5.1 at 3347-3349,
  13.5 at 4659-4660, SCOPE-11 at 5292). `look` calls `may_block`
  first; `never_blocks_proxy.rs`'s
  `the_app_never_waits_with_an_insv_beside_its_lrv_and_the_proxy_toggled`
  opens an `.insv` beside its LRV and toggles the proxy off and on with
  the backend gated and the harness thread marked, its controls,
  camera's `read_trailer` and `proxy::look` on the marked thread, each
  panicking. Its slowest step of a leg, against the test's 250 ms, was
  52 to 95 ms in five runs alone on 2026-12-04 at the fix round's code
  (leg 1 52 to 58 ms, leg 2 80 to 95, leg 3 80 to 93; four at lane B's
  tip, one at the merge, 3e4857b), up to 139 ms in two earlier runs of
  the round and 51 to 119 ms in eight runs at f5a2a5e; one more run at
  f5a2a5e, in a first pass of every suite and starved of CPU (real
  13.7 s, user 5.0 s), failed at 300 ms on leg 1's step 32 and passed
  when rerun alone, a Known issue with the other `never_blocks`
  binaries' first-pass failures.
- **A lock group of two members over the LRV's one stream.** The switch
  (`proxy::tick`, once the master pair has opened and its lenses have
  locked, both lenses' infos are in and the making isn't still waiting
  for its first lens, which can be before the project exists: on W1's
  fixture it is) opens
  `open_locked(lrv, [stream, stream], LockSpec { columns })`, the
  plan's `[0, 0]`, each member decoding the stream and keeping its half.
  A master whose lenses don't lock is never switched (13.2, 13.5): it
  stays shown as its lenses with the lock's notice, and the export
  window's refusal stands.
  `a_master_whose_lenses_dont_lock_stays_its_lenses` holds it on a
  master whose lens 1's keyframes fall on other frames, its LRV
  verified beside it: no proxy, the lock refused on `stss`, the
  LockRefused notice, the raw view, and the export window's
  `LensesDontLock` words with Start off; its control, `insv_lrv`'s
  master in the same window, plays its LRV.
  Each member's columns come from media's half rule,
  `media::lrv::columns`, over the camera file's lens streams and the
  camera table's `lrv_half_track`, the X5 row's `[1, 0]` putting track 1
  on the left and track 0 on the right (`[(832, 832), (0, 832)]` for
  tracks `[0, 1]` at side 832, held by
  `columns_follow_the_x5_rows_half_order_in_both_source_orders`), by
  one path, `media::lrv::columns_of`: `proxy::halves` calls it with the
  probe's camera, looked up in the table (`known::lookup`), and the
  tracks in the order the pair opened in, at the first switch and at a
  reopen (the toggle, the Settings row) alike; `columns_for` is
  `columns_of` on a project's camera source, for the Tier 2 rows. For a
  project of the file under another source (Treat as equirect, an EAC
  pair, a camera source naming other tracks) the pair opens in the
  file's own order, so the halves are cut for that order and the LRV
  plays shown raw, as the lenses were (`AppState::stitched` stitches a
  proxy only where its tracks are a camera source's); before the one
  path that case waited with no word or raised the halves' Unfit
  notice. Code reading holds it, no window test. W1
  holds the first switch's columns by the lens each member shows (its
  step 3, on the fixture's corner codes) and a reopen's against them
  (its control (b)); with `columns_of`'s halves swapped by hand, W1
  failed at its step 1 (197654 of 693x286 pixels more than 1 LSB off),
  and media's row test and export's
  `lrv_places_agrees_with_medias_columns` failed too. Each
  member's half goes into a slot of its own through
  `render::upload::Columns`, a view of the frame's columns, and the two
  show all or none by `pick_pair`. The upload pass reads each member's
  columns by its place, the player stream it is (`members[k]` takes
  `columns[k]`), whatever the group's status (`a_members_columns_hold_whatever_the_groups_status`), so a
  refused group's members still show their halves.
  `two_members_over_one_stream_lock_and_show_their_columns` holds the
  group locked with 64-wide slots, and
  `a_packed_proxy_never_shows_its_halves_apart` holds 0 presents apart
  over its seeds, every slot a half wide, with its lock-off control
  (the lock refused by a one-frame offset, each member picked on its
  own) above 0. A spec past the
  picture fails each frame of its member with `UploadFailed`
  (`invalid_input`), never `GpuFailed`
  (`columns_past_the_picture_fail_each_frame_of_their_member`).
- **D25's paths with no exception.** Path B, where the device is shared,
  has each member's Copier copy that member's whole decoded picture
  (`copy_out`, `shown_regions` at `Placement::FULL`, unchanged), so an
  LRV frame costs two decodes and two whole-picture copies, each
  serving one half, and fills the member's slot from its half of its
  own copy through `Columns::buffer_planes` and `upload_from_buffer`,
  whose end check is wgpu's rule for a buffer-to-texture copy (D31's
  note); the copy path elsewhere fills each slot by `upload_placed`'s
  copies of the half's bytes; and a member with columns is downloaded
  under VA-API's opt-in import rather than imported
  (`a_vaapi_member_with_columns_is_downloaded`). `Columns` refuses an
  odd first column or width under 4:2:0 and 4:2:2. Held on lavapipe by
  `a_columns_upload_is_its_cut_outs_byte_for_byte` (NV12, I420, P010,
  I422 and Gbrp), `a_columns_buffer_fills_a_slot_as_its_bytes_do` and
  `shared_vulkan.rs`'s packed case (which fills both halves from one
  copy, the test's shortcut, not the player's), byte for byte, and on
  the CPU by `columns_are_their_cut_outs_row_for_row` over four layouts,
  one of them 4:2:2. No Tier 1 playback test reaches `copy_out`'s
  columns branch, `upload_on_device`'s download for a member with
  columns, or `import`'s guard; on hardware `zero_copy_lrv_matches_copy`
  is pending odin, and VA-API's download and the guard at run time
  pending huginn.
- **On the master's frames.** Every reading Pat steps, marks or sees is
  on the master's grid (`AppState::clock_info`: the player's clock plus
  the LRV's offset, with the master's stream info held from before the
  switch): frame numbers, marks, In and Out, steps and the bar's end are
  the master's, at 59.94 and 119.88 too, where r is 2 and 4 and the LRV
  holds a half and a quarter of the frames
  (`a_proxy_frame_floors_to_the_masters_grid`, and W3,
  `the_proxys_steps_marks_and_media_are_the_masters`, at 59.94, each
  with the LRV's own grid as its control). The window seeks the player
  exactly to a master clip time less the LRV's lateness
  (`proxy::to_player`), and media's exact seek shows the LRV frame
  with the greatest pts at or before it, never by index; every reading
  comes back on the master's grid through `AppState::clock_info`,
  `proxy::master_frame_at` and `proxy::frame_time`. W3 and
  `lrv_matches_master` hold that frame to `media::lrv::lrv_frame_at`,
  the same rule on the LRV's nominal grid, its frames taken at j / rate
  from 0, as the X5's are (006's 95 packets and 007's 147 start at pts
  0, each 1001 at 1/30000 after the last); a file with gaps or a late
  first pts is outside that rule, and `fit` doesn't look for one. The
  offset's sign is written in six places (`to_player`, `to_proxy`'s
  seek, `clock_info`, `master_frame_at`, `frame_time` and
  `lrv_frame_at`), and a change to it changes all six. The play span
  (`AppState::sync_span`) and the scrub bar's cache shading
  (`transport::scrub_row`) don't go through `to_player`, so they are
  right only at offset zero, which every pair has; duty 118's change
  must map both (`Lrv::offset`'s doc). 007's LRV runs two master
  frames past its master, clamped by the doc's trim (H5, W3), and not
  when the file plays with no doc, a Known issue. Offset 0 is best on
  every pair, by pixels (`lrv_matches_master`, the Tier 2c record in
  `docs/research/m3/lrv.md`, run alone in the cloud on 2026-12-04): the
  medians at the master frame before and after fall below offset 0's on
  all seven, by 0.325292 (009), 0.172423 (004), 0.180525 (005), 0.164410
  (006), 0.013591 (007, where a master frame is a quarter of an LRV
  frame), 0.002929 (008, on a tripod) and 0.172663 (010), so
  `proxy::Lrv.offset` stays `Time::ZERO`. The pairs' median SSIMs, each
  stitched against its master at the LRV's scale, run 0.8568 to 0.9110.
  The row is gated (open question 15, the fix round's reviewed change,
  a02aa61) at `GATE` 0.7836: the rule's gate, the lowest median less 3
  times the largest σ, is 0.856764 (008) − 3 × 0.024405 (010) =
  0.7835504, rounded up so that it is never looser. Every pair's median
  clears it by 0.073164 to 0.127379. The controls are judged at the gate
  in force, `GATE` once it is set: clip 9's halves swapped (0.336481) and
  one frame late (0.539269) fall 0.447119 and 0.244331 below it, and a
  gated run that measures no control fails (on an empty samples folder
  it fails "no control measured", where at f5a2a5e it passed with
  nothing said). The synthetic twin is held at `TWIN_FLOOR` 0.99 at
  every instant (0.998088; its halves swapped, 0.519843, must fail it),
  where a check that couldn't fail stood. The gate would catch a
  one-frame slip on five pairs, whose medians one master frame off run
  0.5393 to 0.7458, and none on 007 or 008 (0.8518 to 0.8974): there
  clip 9's one-frame-late control is the slip made on purpose, which a
  gated run must measure, and the sweep's margins (0.013591, 0.002929)
  are printed, never asserted.
- **A per-viewer setting.** `Settings.proxies`, `Off` or `WhenPresent`,
  is the viewer's, kept with the other settings and never in the
  project (`the_proxies_setting_is_stored_and_old_copies_load`, a stored
  copy without the field loading as `WhenPresent`). View ▸ "Proxies
  (LRV)" and the Settings window's "Play the LRV when present" turn it;
  either reopens the player at the same time, playing if it played,
  with nothing in Edit's history (W2,
  `the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing`, with an
  ordinary open at the same moment as its control). The overlay's first
  line says "proxy" while the LRV plays (`the_overlay_says_proxy`).
  `WhenPresent` is the default, Pat's answer to question 3 (plan 24;
  "Yes, play it by default", 2026-12-04), and the smoke runs keep it
  `Off` (`run.rs`'s smoke settings).
- **The fallback's offer.** With proxies off, any decoder's fallback to
  software on a master whose LRV is verified offers it, whatever the
  playback's pace: the notice, "{reason}; playback may be slow", adds
  "its LRV, {name}, plays in real time" and a "Play the LRV" button
  that turns the setting on
  (`the_fallback_notice_offers_the_lrv_only_when_one_is_verified`, and
  W2's part 2, which hands `PlayerEvent::FellBack` to `AppState::event`,
  since this box has no hardware decoder to fall back from; its control,
  a fallback on a master with no LRV, gives the words it always gave and
  no button). A master whose lenses' lock is refused is never switched,
  so its fallback offers nothing; and since the player sends a lens's
  fallback at its open, before it settles the lock, an offer raised
  while the lock was pending is taken back once it refuses, the notice
  said again with no offer and no button
  (`a_refused_lock_offers_no_lrv_and_takes_its_offer_back`, and
  `a_master_whose_lenses_dont_lock_stays_its_lenses`, whose control,
  `insv_lrv`'s master, keeps both offers). Once a proxy for the file is
  in force or has failed, `proxy::offer` gives none and the tick takes
  any offer back the same way (`a_failed_lrv_is_offered_no_more`, whose
  control, a file with no proxy, still offers): `proxy::barred` and
  `offer` are the one gate, so the button is up only where a press
  would switch. Each banner lays its buttons out first, right to left,
  and wraps its words in the width left of them
  (`a_banners_words_are_clear_of_its_buttons` at 960 × 600, with the
  old layout as its control), in frames of 6 points' margin across and
  4 down.
- **A failed LRV gives way to the master.** An LRV that verifies and
  fits but fails to open or decode raises the `ProxyMissing` notice
  "{name} couldn't be opened: {why}; the master plays", the master
  playing, and `proxy::failure_reason` gives the why in the player's
  words: for the lock's `open` field the error the member failed with
  (its stream's error, set under the lock that refuses the group, so
  it is there before the `DecodeFailed` event is read), else an
  `OpenFailed` or `DecodeFailed` notice's impact, else the lock's own
  words (`lock_words`, shared with `Notice::lock_refused`); for `slots`,
  `timing` and every other field, the lock's words. The field's name
  is never the reason. `a_failed_lrv_says_why_in_the_players_words`
  holds the order over 13 rows, with HEAD's rule (the field's name), the
  stream arm removed and the notices read first as its controls;
  `an_lrv_that_cant_be_decoded_gives_way_to_the_master` holds it in the
  window on `insv_lrv_broken`, whose LRV's media payload is overwritten
  in place (its length and trailer kept): "cannot decode {path}:
  decoding: Invalid data found when processing input".
- **The seam's tools.** Measure seam is off under a proxy, its reason
  "Turn proxies off to measure the seam" (`PROXY_MEASURE`,
  `measure_seam_says_turn_proxies_off`); Estimate distance stays, since
  it decodes the master's own frames, through a rig at the master's
  sides (`proxy::master_rig`, held in W3 with the viewer's rig at the
  LRV's sides as its control).
- **Not in the project, never for export or agents.** A project made
  with proxies on is the master's (D68's "No proxy field" holds); an
  export reads the master (W4,
  `an_export_with_proxies_on_decodes_the_master`: the window's export
  under the proxy the library's luma byte for byte on 30 frames, its
  control a master at the LRV's side, 38.93 dB and 0.98403 against the
  45 dB and 0.9937 floor); `spherecut render` and every agent tool read
  the master, and tools/list is unchanged by this slice (12,287 of
  12,288 bytes). The window's exposure analysis keeps its own LRV rule
  (D72's note).
- **The sound** under a proxy is the LRV's own AAC, of another length
  (145 against 146 frames on 006, 228 against 226 on 007), a Known
  issue.
- **Rung 6** (4.2): the viewer's proxy is the master downscaled. W1,
  `rung6_the_viewers_proxy_is_the_master_downscaled`, holds the
  window's picture within 1 LSB of the still renderer's on the test's
  own cut of LRV frame 7, and against the master's own lenses through
  the rig at 384 at `RUNG6_FLOOR` (35.0 dB, 0.971; 37.926 dB and
  0.97411 on 2026-12-04); its controls, the references' halves and
  lenses swapped and the app's columns swapped
  (`Controls::proxy_halves_swapped`), miss both. `lrv_packed_vs_pair`
  (`dfish_view_rows`) draws the packed picture's halves as the
  unpacked pair bit for bit (0 samples differing), its controls the
  halves swapped (47,016 samples differing) and one slot with rects,
  whose mips bleed across the halves (101.50 LSB).
- **The rows on hardware**, each with a Tier 1 half: clip 8's LRV in
  `bench_playback_x5_stitched`, gated at 0 dropped on `Auto`'s hardware
  kind (path B on odin with its frames kept on the GPU, a Vulkan run
  that copies failing; VA-API's copy on huginn), skipping with the
  reason named when clip 8's take or the samples are missing;
  `bench_seek_lrv_stitched`, from `player.seek` to the first present of
  both halves, p95 under 150 ms, both members on path B (`seeks_on`,
  which a Tier 1 run now reaches with its controls); and
  `zero_copy_lrv_matches_copy`, clip 9's LRV on path B every locked way
  the pair check plays clip 9. All three, and `lrv_packed_vs_pair` on
  RADV, are pending odin.

Why: the LRV is its master scaled by exactly 1.000. Separate slots
avoid D31's bleed, which the one-slot control above measures. Slots,
uploads and the presenter go by stream and time, so two halves of one
frame show together only through the lock; a second 1664 × 832 decode
costs little (at worst 15 to 17× real time on odin) and reuses the lock
whole, where a part index would change every (stream, time) match in
playback. Path B is D25's default, Pat's choice, and the crop costs it
one check. LRV counts differ at 59.94 and 119.88, so the time map reads
pts.

Considered: a part index on each frame (every match in playback
changes); one slot with rects (D31's bleed); the player's open job for
the lookup (above); playing a NameOnly LRV with a warning; a proxy
field in the project (D68); the LRV for export or agents (the master
is the record); the LRV's frames by index.

Revisit if: odin's rows show the second decode or the crop costing what
the row says it doesn't (`bench_playback_x5_stitched`'s clip 8 LRV case
dropping frames, `bench_seek_lrv_stitched` past 150 ms), when path B's
Copier could copy only its member's columns; a camera's LRV isn't its
master scaled by exactly 1.000; the offset sweep finds a nonzero offset
on a later take; an LRV with gaps in its pts or a late first one.

## D72. Exposure and white balance: the overlap's ratio split between the lenses, one zero-phase track per clip analysed as a job, a new camera project analysed as it opens

*2026-12-03, M3.15. From `docs/design/m3-plan.md` section 16, its D72
(section 23), 13.3's Exposure line, 13.5's analysis and 14's
`set_stitch` gains. Updates D56 and D58, and D65, D68, D69, D70 and
D73, whose notes of this date say what changed in each.*

What, as `crates/render`, `crates/export`, `crates/core`, `crates/app`
and `crates/agent` have it:

- **The estimator** (`render::seam::gain`). Per frame, L = ln(L1/L0)
  by channel, block 1's linear light over block 0's, from the two
  lenses' strips at the stitch's own rays at unit gain, on
  `StripSpec::TIER1` (1372 × 61, the plan's "coarse mips"), pixel (i,
  j) of one strip against (i, j) of the other with no shift searched
  (`frame_log_ratio`). The cuts, in order: a sample both lenses cover
  with luma above 0 on both; a sample with any channel of either lens
  past `CLIP` 0.95 left out whole; of the m left, the ⌊`STEEPEST` · m⌋
  (0.2) with the largest gradient (the larger of the two lenses' |∇ ln
  Y|) left out; a channel under `DARK` 0.01 on either lens leaves out
  that channel's ratio only; each channel's median, none with fewer
  than `MIN_SAMPLES` 200 left, where `hold` holds the last measured.
  L is stored by calibration block, as `Gains::Auto` stores it, and
  split by `Gains::at` alone: exp(+L/2) to block 0 and exp(−L/2) to
  block 1, so the two lenses meet at √(L0·L1) and neither is the
  reference. The track is smoothed with zero phase (`smooth`): a
  one-pole of time constant `TAU_S` 1.2 s (a = exp(−1/(rate_hz · τ)),
  0.8119363461506349 at 4 Hz) run forward then backward inside each
  segment, a constant passed bit for bit, and a segment restarts at
  each of record 4's shutter steps past `STEP_LN` 0.05 in |Δ ln s|
  (`restarts`), at the first sample whose frame reaches it. Every
  stored ratio keeps within `LOG_RATIO_MAX`, ln 16, the f32 within
  `LOG_RATIO_MAX_F32` (`0x4031_7217`, the largest f32 not above ln 16,
  by `to_f32`, never `as f32`, which rounds past it). `ESTIMATOR` 1 is
  the track's `estimator`. `seam_step` is rung 1's step across the seam
  before and after a pair of gains: by channel, the mean over the kept
  pixels of sRGB-OETF(g1 · lens 1) − sRGB-OETF(g0 · lens 0) in 8-bit
  display LSB.
- **The analysis** (`export::analysis`, one driver for the window's
  job and the agent's). `analyse(Request)` gives an `Outcome` (the
  `Gains::Auto` to store with its basis, `gains_basis` of the tune, and
  its input: the file read, its fingerprint and its sampling; the raw
  ratios, the segments' starts, `one_segment` saying why record 4 gave
  none, the `lost` targets, `lrv_passed_over`, the `DecodeReport` and
  `frames_decoded`) or an `AnalysisError` (`Cancelled`, `Refused`,
  `Open`, `Decode`, `Apart`, `Unmeasured`, `Strips`). `Frames::FourHz`
  reads every n-th frame, n = round(fps / 4) from the stream's rational
  rate (`gain::every_n`), stored as `Sampling::Every { n }` with
  `rate_hz` fps / n exactly (`gain::sample_rate_hz`: n 7 and 4.2814 Hz
  at 29.97); `Frames::Keyframes` reads the stream's keyframes alone (an
  even GOP stored as `Sampling::Keyframes {}` at fps / g, an uneven one
  `Refused`), built, measured on every take and offered to no one.
  `targets` gives the frames and `walk` hands each pair of them to a
  callback, the tests' and Tier 2c's step measure. It reads the
  master's LRV in its place when the caller asks (`prefer_lrv`, the
  window's job alone) and `verify_companion` verifies it, split on the
  CPU into its halves by the row's `lrv_half_track`, each half placed
  by the camera file's lens stream it shows among the source's
  `tracks` (`lrv_places`), and stored as `Analysed::Lrv` with the
  LRV's fingerprint, its samples placed at the master's clip times;
  the master otherwise, `lrv_passed_over` saying why (a source whose
  tracks aren't its file's lens streams among the reasons), and always
  for agents and Tier 2c (D71). Both lenses open
  by the export's own pair arm (`pair_decode_mode`, K1's choice) and
  are read in lockstep on the job's one thread: frame by frame at 30
  fps or less (Rule A), catching up past non-reference frames above it
  (Rule B), the skip asked for again after each target's catch-up, up
  to the least gap between targets (`VideoRequest::rearm_skip`, media's
  `RearmSkip`, which export and playback leave off), and only in a
  stream that doesn't reorder its frames: the X5's masters read so far
  don't (006's and 007's decoders give 0 for `has_b_frames` and
  `video_delay`), and their LRVs, read under Rule A, do.
  `frames_decoded` counts frame 0 once. While the viewer plays it
  stands aside (`Pace::stand_aside`, D56) before the master's probe,
  before each open and before each decoder call: each frame under Rule
  A, and under Rule B each target's catch-up and each frame it then
  reads. Its cancel flag, also each decoder's interrupt and the stand-asides'
  stop, ends a decoding worker within the frame (Rule A) or the target
  (Rule B) in flight, and a waiting one at its next pass. A
  target frame that never comes is held and listed; a run fails only
  when nothing is measured (`Unmeasured`) or the lenses are apart.
  The window's and the agent's analyses take the strips on a GPU, in
  production and in their tests alike: the window's job on its own
  `Gpu::beside`, which is lavapipe in the window's tests, and the agent
  on its one headless device, `SPHERECUT_ADAPTER`'s choice else the
  adapter Auto picks (lavapipe on a box with no GPU); each falls back
  to `StripsOn::Cpu` only when no device opens. The estimator's own
  tests (hand-built strips), export's analysis tests
  (`tests/analysis.rs`, `tests/analysis_pace.rs`) and Tier 2c take the
  CPU reference's strips (`StripsOn::Cpu`, plan 4.1 rule 2). GPU and
  CPU are held within 0.002 by
  `the_estimators_ratio_agrees_on_gpu_and_cpu_strips`. `still_holds`
  says whether an answer still fits the source it was asked on (the
  basis, then the pair's tracks, front track, calibration and geometry,
  then the gains: `Stale::Basis`, `Pair`, `Gains`): the tune's lens
  angles and stitch distance are compared through its basis, and what
  the basis leaves out is not compared (the feather, each lens's
  centre, radius scale, ξ delta and θ_max, the camera and the profile
  reference). `track_is_stale` says whether a stored Auto track's
  basis is no longer its tune's. `STEP_LABEL`, "Exposure match", is
  the one undo step either caller records.
- **The bound** (core's `validate`): an Auto track's every ratio within
  ±ln 16 (2.772588722239781), so that each block's gain, exp(±L/2),
  reaches Fixed's 0.25 to 4 exactly and no further, which closes Q6: no
  stored track's gain reaches the shader as infinite. An Auto with no
  samples is still refused (`crates/core/src/project/validate.rs`'s
  `check_gains`). No stored shape changed and no schema was bumped
  (D68's note of this date).
- **The window** (`app::exposure`). The Stitch pane's pair branch has an
  Exposure line between Estimate distance's rows and the Profile line,
  inside 960 × 600: "Exposure:", the stored mode as three radio
  buttons, Off, Fixed and Auto, and the ratio the stored gains take out
  at the frame on screen, "lens B / lens A: red 1.050, green 1.000,
  blue 0.952". Off stores Off. Fixed stores `Gains::at` of the frame on
  screen (ones from Off), so the picture doesn't jump, and offers Match
  now, which measures the ratio from the two frames on screen and
  records it as one step, "Match now" (disabled with "Needs the pair
  stitched in the viewer" or "Pause to match"; "Nothing set: too few
  samples at the seam" names the channels it couldn't measure); a
  ratio past ln 16 in a channel records nothing and shows validate's
  words ("media 1's source.gains.rgb[0][0] of 4.020050083437604 is
  outside 0.25 to 4"), where Auto clamps its track there, since a
  clamped pair of gains would be recorded as a match it isn't. Auto
  records nothing until its analysis answers: "Analysing the exposure…
  d of t samples" with Cancel, or "Waiting while the viewer plays"
  (shown while the viewer is set to play, which the job stands aside
  for; the analysis's count shows that it did), then one step,
  "Exposure match", and "Analysed n samples of the file" (or "of its
  LRV"), with ", k exposure changes among them" and
  ", m held over a frame that never came" where there were any; Cancel
  leaves the mode as it was. A stale track says "Measured under another
  stitch: used until it is analysed again" beside Analyse, and the
  viewer uses it meanwhile. The analysis is a job on a pace of its own,
  `AppState::exposure_pace`, beside the export's and Estimate
  distance's. Its answer, and Match now's, is taken only while its key
  holds, the project's generation, the media and the stored source as
  at the press, compared by `still_holds` and never by `rig_rev`, which
  a gains-only or feather edit moves; it is held while a number of the
  pane's is being changed, and a key that no longer holds gives "The
  stitch changed while it ran: press it again" and no edit. An edit
  that leaves the track stale arms the quiet rerun, never an undo or a
  redo (undoing "Exposure match" keeps its redo); it starts once the
  window has been quiet for `QUIET`, 1 s: the viewer stopped, no number
  being changed and no seam drag up. Opening a saved project never
  arms it, even with a step on top that left the track stale
  (`exposure::loaded`, from `poll_loading`): Analyse reruns a stale
  track there. A new camera project starts its analysis as it opens
  (`AppState::exposure_on_open`, set by
  `run::configure` outside `--smoke`, so a smoke run starts none),
  keyed on the source as the profile default's step left it, so that
  its "Exposure match" lands as a step of its own after that one and is
  undone on its own, and the project is dirty once that step lands;
  `media::project` still makes `Gains::Off {}`, since an Auto with no
  samples can't be stored.
- **Agents** (`agent::ops::exposure`, the D58 table's second kind of
  job). An `edit` whose `set_stitch` has `gains` `{"mode": "auto"}`
  alone saves one step, "Set stitch", that puts back the gains as
  loaded (changing nothing else unless it sets a `tune` too), and
  answers with `job`, whose worker runs the analysis on the master with
  no pace and the job's stop flag as its cancel, then locks, loads and
  checks the project against what the edit saved, and records one more
  step, "Exposure match", by the agent, saved as `edit` saves: decoding
  never happens inside `edit` (16). `job` reports it as `kind`
  `"exposure_match"` with its `file`, `media`, `samples: {done, total}`
  and `frames_decoded` and no `check`; once done, the revision, the
  label and `history_reset: true` where the history no longer matched;
  once failed, `stale_basis` where the media's tune, tracks, front
  track, calibration, geometry or gains changed meanwhile or it is gone,
  among the others docs/agents.md lists; once cancelled, `"recorded":
  "nothing"`. A job stale before it starts fails `stale_basis` at once,
  having decoded nothing ("... since its Auto edit, before the job
  measured anything"), its `next` sending the agent to measure anew
  where the tune or the pair moved and to `project` where the gains
  were set meanwhile. An analysis that measures nothing is `bad_edit`,
  and an analysis's refusal `not_equirect` for now. A cancel sent while
  the job waits for the project's lock after its analysis ends it
  within one try of that wait (`LOCK_TRY`, 100 ms, within `LOCK_WAIT`'s
  2 s), where before the fix round it ended `project_locked` after 2 s.
  Two in one call, one beside another edit of that media's gains, or
  one of a media the call adds are `bad_argument` before
  anything is saved, and a full queue `busy`, its room reserved before
  the save (`Jobs::reserve`). `spherecut call` refuses it (`bad_argument`
  at `edits[i].gains`), as it refuses `render` and `job`. The summary
  carries `"stale": true` beside an `auto` mode whose track's basis
  isn't the tune's, and `project create` keeps a camera's gains Off.
- **What holds it.** Section 16's parity:
  `rung4_auto_twin_matches_its_zero_phase_track` (export's
  `tests/stitched.rs`) exports a zero-phase Auto track on 11.5's still
  fixture and holds it to that track's reference, the one rung 5 holds
  the viewer to, 3.81 dB and 0.00338 above its floor (43.5 dB, 0.9932),
  while the same export against a causal filter's track misses by 4.80
  dB: a viewer with a causal filter would fail. The window's path end to
  end, on synth's planted twin, is unit (b)'s
  `a_new_camera_project_starts_its_analysis_once_asked` with the
  slice's steps (the viewer stopped, the planted gain recovered within
  ln 1.01, one step, the step at the seam under 1 LSB at the stitch's
  rays, the preview's key moved, an export from the window nearer the
  library's export with the track than without, the stale track's
  rerun, and an agent's job on the same project agreeing with the
  window's track within 0.002). P-GAIN (`p_gain_on_pats_takes`)
  gives Auto over the seven takes measured (004 to 010; take 17 has no
  file): every take's ratio passes ln 1.01 in some channel, by track
  from −0.1078 (005, blue) to +0.0206 (010, red), and every take but 007
  moves past ln 1.005, 010 most (0.1576 to 0.2094); 008's by track,
  −0.0120, −0.0383 and −0.0669, sits beside the fit's −0.0120, −0.0365
  and −0.0602 (`docs/research/m3/fit-clip8.md`).
- **What is recorded, not gated.** Pat's clip 9 (Tier 2c,
  `exposure_step_after_match`, 19.4's row), analysed on the master as
  an agent's analysis reads it: the match by the master's track lowers
  the step's p95 over 63 1 s windows from 10.135 to 9.281 LSB (σ, the
  window spread, 6.061; se 0.764), and by the LRV's track, which the
  window stores on clip 9, to 9.256 (σ 6.127). The rule would set a
  floor at 27.46 LSB with σ the window spread, or 11.57 with σ = se;
  both lie above the gains-off p95 of 10.135, so neither would fail
  with the match off, and the floor holds nothing on clip 9. Paired by
  window the match lowers the step by a mean 0.853 LSB (se 0.131), and
  13 of 63 windows rose, by up to 1.449. On a handheld clip the step
  holds the seam's misregistration and parallax, which no gain takes
  out, while on the planted twin the match leaves 0.065 LSB of 22.067
  (0.035 by its LRV's track); take 17, which 19.4 names, has no file
  yet (`docs/research/m3/exposure.md`).

As built, the slice departs from a binding text in these places, each
for amendment 16 to carry: plan 16's "about 64 × 512 samples per lens"
(4782) is `StripSpec::TIER1`'s 1372 × 61 over the stitch's ±8° band,
the fit's own strips, so the estimator and the fit read one grid;
amendment 14's T12 key (2388-2389) is read, for the analysis and Match
now, as the basis, the tracks, front track, calibration, geometry and
gains as at the press, without `rig_rev`, and held while a number is
being changed; D72's "before each frame" is kept under Rule A and read
as before each target under Rule B, so what finishes after play starts
is one target's catch-up; "at 4 Hz" is every n-th frame, n = round(fps
/ 4): 3.996 to 4.281 Hz at the X5's rates (29.97, 25, 59.94 and 119.88
fps), 3.75 Hz at 30 fps; "record 4 marks restarts" is a shutter step
past `STEP_LN` 0.05 in |Δ ln s|, a constant no text names; 5.1's and
13.5's lists of the jobs that call camera's readers (3346-3348,
4659-4661) gain the window's analysis and the agent's; 11.2's "an Auto
track with a positive rate and finite ratios" (4467-4468) is now |L| ≤
ln 16, Fixed's reach, which Auto clamps a track to and Match now
refuses past; the LRV's clip time is taken as its master's, its
samples placed at the master's clip times; σ in 19.4's rule is read as
the window spread, the sample sd of the windows' p95s; an analysis
that measures nothing is `bad_edit`, and a source changed under the
agent's job `stale_basis`, a new code; the strips are taken on the
caller's GPU where a device opens and on the CPU where none does; and
a new camera project is dirty once its "Exposure match" lands, which
amendment 15's "counted clean (`Doc::mark_clean`)" (2499-2500) no
longer covers.

The review's two findings on the slice's own bounds came back so.
Rule B's skip decoded 70.7 % of the frames up to the last target on
006 and 60.2 % on 007, not under 60 %: lifted once a target's packet
went in, it was re-armed late, only at the next catch-up, so n packets
after each target's went in whole on n frame threads (n − 1 until its
frame came out, and the one the reader decodes ahead of the frame it
hands out), 5 on this box's 4 cores. Re-armed after each target's
catch-up (above), it decodes 55.8 % on 006 and 50.8 % on 007 at this
box's 5 frame threads, and `p_gain_on_pats_takes` holds it there; at
16 frame threads, which FFmpeg picks on a box of 15 or more logical
CPUs, 006's share is 64.1 %, over the bound, since its gap of 15
frames is shorter than the threads' reach (007's, 30 frames, holds at
51.7 %). The LRV's track passes ln 1.005 of its master's on clips 9
(0.0341) and 10 (0.0118), so the fix round measured the step after
both: on clip 9 the master's track leaves a p95 of 9.281 LSB and the
LRV's 9.256 (−0.025; 25 of 63 windows above the master's, by up to
1.031 in 11 to 12 s), on clip 10 20.543 and 20.475 (−0.068), against
10.135 and 25.416 with the gains off. The rule it set keeps the
window's preference for a verified LRV where, on 009 and on 010, the
LRV's p95 is at most 0.25 LSB above the master's and under the
gains-off p95; both keep it, so the window reads the LRV and stores
its track, from which an agent's master-read track differs by up to
0.0341 (`docs/research/m3/exposure.md`).

Why: the X5 records no per-lens exposure or white balance, so the two
lenses' levels can only be compared where both see the same rays, in
the overlap the stitch itself draws; a ratio taken at the stitch's own
rays at unit gain measures what the seam shows. Split symmetrically,
the match moves each lens half way, so neither lens is favoured and the
sphere's mean level stays. A zero-phase track has no lag, so a slow
exposure drift is matched at the frame it happens, which a causal
filter would trail (the parity's control shows by how much), and one
track stored per clip keeps the project whole: the export and agents
render what the viewer shows without analysing anything. The analysis
decodes the whole clip at 4 Hz (16's "costed as the full decode it
is", MEDIA-11), so it is a job: in the window it stands aside while the
viewer plays, on Pat's D56 choice, since a second decoder on the
viewer's engine made the viewer drop frames; for agents it is a D58
job, since an `edit` answers within its call and a decode of minutes
would hold the project's lock. A new camera project starts its own
analysis because P-GAIN gives Auto as the default, and an Auto can't
be stored before it is measured.

Considered: a causal filter in the viewer (the parity's control);
the CPU in production (its strips on clip 9 beyond the decode: about
136 s by the design's estimate [est], measured at 174.6 and 280.8 s in
M3.15's first runs and 194.9 and 197.8 s in its fix round's, on this
box's 4 cores); keyframes alone (built and measured, offered to no one
until every take, take 17 among them, is within ln 1.005 of its 4 Hz
track, plan 16 and 4.3; none is, at 0.0122 to 0.2348); an Auto stored
as the default (validate refuses one with no samples); a new
`Sampling` variant for 4 Hz (a schema change, D68); `rig_rev` in the
job's key, which a gains-only or feather edit moves; decoding inside
`edit` (16 forbids it); the analysis on the export's pace or Estimate
distance's, whose counts are their own.

Revisit if: take 17 sets the gate or moves the default; odin's decode
(about 33 s on clip 9 on Vulkan Video [C], unmeasured) or the GPU
strips at 8K on RADV change what the window should read; M3.14's proxy
changes which file the window analyses; a take where the LRV's track
leaves the step more than 0.25 LSB above the master's, or a box that
decodes in software on 15 or more frame threads, where 006's share
passes Rule B's bound (64.1 % at 16), changes which file or which
frames the analysis reads; or a profile is to carry gains
(11.1 keeps them out, D73's Revisit).

*Updated 2026-12-04 by D71 (M3.14):* the window's analysis keeps its
own LRV rule (`prefer_lrv`, M3.15's `lrv_of` and its CPU split, held to
media's half rule by export's `lrv_places_agrees_with_medias_columns`,
which since M3.14's fix round calls `media::lrv::columns_of` with synth's
X5 model and firmware, so it reaches camera's table; `read_master` takes
the fewer of the lenses' frames itself, the rule `media::lrv::master_frames`
gives the window, and doesn't call it yet),
and the proxies setting doesn't change which file it analyses, which
answers the Revisit's "M3.14's proxy changes which file the window
analyses": it doesn't.

## D73. Stitch profiles: a camera's tune kept by its serial in the XDG config, applied by copy with provenance, a default for its new clips

*2026-12-02, M3.16. From `docs/design/m3-plan.md` section 17, its D73
(section 23), 13.3's Profile line, 13.5's slow profile directory and
14's `apply_profile` row. Updates D15, D22, D28, D45, D57, D62 and
D70, whose notes of this date say what changed in each.*

What, as `crates/core`, `crates/camera`, `crates/app` and
`crates/agent` have it:

- **The user's folders** (`core::dirs`): section 17's two,
  `config_home` (an absolute `XDG_CONFIG_HOME`, else an absolute `HOME`
  joined with `.config`, else none) and `data_home` (`XDG_DATA_HOME`,
  else `.local/share` under `HOME`), and a third, `home`, for the CLI's
  install-skill, whose two links are made under `HOME` and whose words
  name it. Each sits over a pure `*_from` form that takes the
  environment as a getter, since no test can set a variable (edition
  2024's `set_var` is unsafe, and core forbids unsafe); a relative or
  empty value counts as unset, as the XDG rule has it.
  `cli/src/skill.rs`'s `Places::from_env` is on them and reads no
  variable of its own, its words, output and three tests as they were.
- **The store** (`camera::profile`, the one module of camera that opens
  files by path: its own in a camera's folder one name below a root its
  caller gives, inside the root by name only, since a camera's folder
  that is a symbolic link is followed, and through `load` a path its
  caller gives):
  `root(config_home)` is `<config home>/spherecut/stitch`, a camera's
  folder in it is `<make>-<model>-<serial>`, each part escaped one to
  one (`%` and two hex digits for `%`, `-`, `/`, a control byte and a
  leading `.`), so the X5's is `Insta360-Insta360 X5-<serial>`, the
  vendor named twice, and each profile is `<name>.json` there. A camera
  with a part missing or empty, or whose folder's name would be over
  255 bytes, has no folder (`NoFolder`): the window offers it no
  profile and says why, and an agent can still apply one by path.
- **The file**, `spherecut.stitch-profile` schema 1: `format`,
  `schema`, `name`, `camera`, `calibration_hash`, `geometry`, `tune`
  and `saved`, every key present and none unknown, `geometry` null
  where there is none as D68 writes every source key, pretty JSON
  ending in a newline. The name is the file's stem (else
  `NameDiffers`), so the window's list and an agent's path agree, and
  1 to 100 bytes (`MAX_NAME_BYTES`) of UTF-8 with no `/`, control
  character or leading `.`; the calibration hash is 16 lowercase hex
  digits, so a warning can quote it raw; `saved` is whole Unix seconds
  the caller gives, the workspace having no date crate. A file is at
  most 1 MiB (`MAX_BYTES`), opened through `core::fs::open_regular`,
  which never waits on what the path names and refuses a larger file by
  its size. A newer schema is `Newer`, never damage; a schema below 1 or
  not a whole number is `NotAProfile`. A geometry is kept only when it
  is `Fitted` or the user's (8.7), so an X5 profile holds the tune alone
  while the X5's row is provisional, and never the gains or a clip's
  exposure (11.1). `save` checks with `parse` that what it would write
  reads back, so a bad name, hash or number writes nothing, then writes
  through `TempFile::persist_replace` (D16); folders are made with the
  default mode. Unlike an output D16 writes, a stitch profile or
  `default` mark that is a symbolic link is replaced by the save, never
  written through: its target is left as it was, a dangling link's
  target is never made, and a link to what isn't a regular file refuses
  the save ("creating the stitch profile's temporary file", `Io` with
  `InvalidInput` for `/dev/null` or a pipe, `IsADirectory` for a
  folder); a read follows a link. `list` gives every `<name>.json` of
  the camera's folder in the names' byte order (by the stem, so
  "Indoor" before "Indoor 2"), a corrupt one with its error, never
  applied, and leaves out every name that begins with a dot, which no
  stitch profile may have (an editor's lock link, core's temporary
  file); `load` refuses such a file by its name (`BadName`).
- **Applying** (`profile::edits`, which reads nothing): another
  camera's profile is refused by the part that differs (make, model or
  serial; the firmware is kept and never compared). A profile of the
  tune alone is one `set_stitch` with the tune and no gains, and one
  with a geometry is one `set_source` carrying the geometry and the
  tune, section 17's two edits' end state in one step, since
  `validate` runs after each edit and could refuse between them. Either
  carries `ProfileRef { name, hash }`, the hash FNV-1a of the file's
  bytes as read: the project keeps its own copy, and the name only as
  provenance, so a later edit of the profile, or its deletion, changes
  no project and no render (section 17's tests 3 and 4, in camera's
  and render's tests and through the binaries in cli's
  `tests/profile.rs`), and a hand edit of the tune clears the
  reference. A profile saved for another calibration hash (a factory
  recalibration) applies all the same, with a warning naming both
  hashes.
- **The default** (`mark_default`, `default_of`): a file named `default`
  in the camera's folder, holding the profile's name and a newline,
  written atomically. The window applies it to its untitled project of
  a camera's file alone (not to "Stitch it", a loaded project or
  agents' `create`), read on the job that makes the project
  (`default_for`), as the new project's first undo step with the doc
  counted clean (`Doc::mark_clean`), under an Info notice "Opened with
  this camera's stitch profile <name>" (a Warning naming both hashes,
  with the same Undo, when it was saved for another calibration) whose
  Undo takes it back while its step is the top one: a later step takes
  the button away and leaves the notice up, an undo back to the step
  brings it back, the user's dismissal of the notice is kept either way,
  and Edit ▸ Undo takes the default back after later steps. A camera
  with no folder or no mark has no default, and its new project no
  notice; a mark whose stitch profile is gone (`Io` with `NotFound`),
  corrupt or another camera's, a mark with no name or over 101 bytes
  (`BadName`), one that isn't a regular file (`NotAFile`) or can't be
  read (`Io`), or a default `edits` or core refuses, is a warning,
  "This camera's stitch profile wasn't applied", with nothing applied
  and the doc clean.
- **The window** (`crate::profile`): the Stitch pane's pair branch ends
  with "Profile: <name>" ("none" with no profile) and Apply… (13.3's
  "Apply ▾", which egui's bundled fonts can't draw), Save profile as…
  (its window "Save stitch profile", apart from the File menu's "Save
  as…") and Use for this camera, after Measure seam and Estimate
  distance (D70's note of this date). Every store read or write runs
  off the UI thread: list, save and mark on a profile job, a new
  project's default on the making job, and only the pure calls
  (`edits`, `check_name`, `of_source`, `folder_name`) on the UI thread;
  `Reframe::profile_pending`, beside `pending`, keeps the idle window
  repainting; the jobs are joined at exit; and `Controls.profile_hold`
  is the tests' slow profile directory (`never_blocks_profile.rs`). Use
  for this camera marks the profile the session last saved or applied
  for the media (an applied one only while the project still has it,
  by `Current`'s `applied` reference), else the media's own profile
  once a listing has found it unchanged, and names what it marked in an
  Info notice. The root is `root_for`'s:
  `$XDG_CONFIG_HOME/spherecut/stitch`, else
  `~/.config/spherecut/stitch`, none with neither and none under
  `--smoke`, set by `run::configure`, which the smoke tests' app goes
  through too; eframe's storage holds no profile. The app depends on
  camera for the store.
- **Agents** (`edit`'s `apply_profile {media, path}`, the server's own
  op, `reference::SERVER_OPS`): the media is checked first, then the
  file is opened by its path beneath the roots (`Roots::open_file`, the
  write root read from too, D45), held to `MAX_BYTES` and read through
  the descriptor the roots opened, then `profile::read` and `edits`, as
  one undo step labelled "Apply profile". A corrupt profile is the new
  code `bad_profile` at `edits[i].path`, in camera's words, in dry runs
  too; another camera's is `bad_edit` `invalid`, naming the part and no
  value; a geometry profile beside another edit of its media but
  `set_caps` is `bad_argument`; another calibration's applies with the
  `other_calibration` warning naming both hashes. `project create`
  applies no default: a default would read the store whether or not a
  root holds it (D45's note of this date says when one does), and its
  folder's name holds the serial, which the summary never gives.

Why: a lens pair's calibration is the unit's own (section 17's [F]),
so a tune made on one take fits the next takes of that body and of no
other: keying the folder by make, model and serial offers only that
camera's profiles, and the calibration hash tells a factory
recalibration from another camera. Applying by copy, the profile named
and its bytes hashed, keeps a project whole: it renders the same
without the profile, after the profile changes and in agents' hands,
as D68's source holds all its render reads. eframe's storage
(`run.rs`) is invisible to the CLI and agents, while a file in the
XDG config is one a user can see, copy and delete. A default that
opens a new clip with the camera's tune is the M3 Summary's "later
clips from the camera open with it"; as the new project's first step,
clean, with a notice and an Undo, it hides nothing and costs one press
to refuse. Agents reach a profile as they reach every file, beneath a
root (D45).

Considered: eframe's storage (23's row); a profile with a geometry as
a `set_source` and then a `set_stitch`, which `validate` could refuse
between the two; widening `damaged` (media's) or `bad_project` (a
project's) for a corrupt profile, where `bad_profile` names what is
wrong and where; counting the profile jobs in `Reframe::pending`, whose
readers take it as the file still opening, loading or saving; a
default on agents' `project create`, which would read the store
whether or not a root holds it, by a serial the summary never gives;
reaching the store through media rather than the app depending on
camera, a pass-through with no other reason; a date crate for `saved`
(section 20 forbids one); folders made 0700, left at the default mode
as skill.rs makes its folder, since the XDG spec's word on modes
couldn't be read here.

Revisit if: M3.12's takes 14 and 15 settle the X5's row (a profile may
then carry a fitted geometry, and a tune saved over the provisional
row may want saving again); a factory recalibration shows on Pat's
camera; Pat wants profiles shared between machines or kept private;
the file needs a schema 2; or M3.15's Exposure line puts gains in a
profile's reach (11.1 keeps them out).

*Updated 2026-12-03 by D72 (M3.15):* the Exposure line edits the gains
alone (`set_stitch` with `tune: None` and `profile: None`), so a profile
still carries no gains, a tune applied from one keeps the stored gains,
and an analysis keeps the tune and its profile. A new camera project's
"Exposure match" lands as an ordinary step after the profile default's
first step and is undone on its own. The default's notice offers its
Undo only while the default's step is on top (`profile::offer_undo`),
so once the match has landed that Undo is taken away: Edit ▸ Undo takes
back the match, which offers the notice's Undo again, and then the
default.
The default's step is counted clean (`Doc::mark_clean`) and the
match's isn't, so a new camera project is dirty once its "Exposure
match" lands, which amendment 15's "counted clean" line no longer
covers: a clip opened and closed after its match has landed is not
untouched. Whether the match is to count clean too is Pat's (PROGRESS.md,
Waiting on Pat).

## D77. A slot's 8-bit planes can't be rendered to: RADV's DCC and odin's wrong luma blocks

*2026-11-11, M3 slice M3.8's fix round. Updates D25 and D31. What it
says of Mesa's code is recalled, not read: the cloud box's proxy turns
away gitlab.freedesktop.org and GitHub's Mesa mirror, so each such
statement is marked, and the guards below check it on odin.*

The fault:

- **Where.** odin: an AMD Radeon RX 7600 (Navi 33, GFX11), Fedora 44,
  kernel 7.2.9, Mesa 26.2.5 (RADV), FFmpeg 8.1.3, wgpu 30.0.1.
- **The rates** (PR #32, three runs of `zero_copy_pair_matches_copy`,
  D67's check of every slot byte for byte against the copy path): 141
  wrong frames, 118 of them kept on the GPU by path B, 16 kept by path
  A, 6 copied on path B's runs and 1 on path A's. That is 3.3 % of the
  frames kept on the GPU, paths A and B alike, and 0.17 % of the frames
  copied through memory.
- **The signature.** Luma only, an `R8Unorm` plane (3840×3840, 6
  levels), never chroma (`Rg8Unorm`, 1920×1920, 5 levels), though both
  are written in the same submissions. Almost always one 4×2 block, at
  x mod 8 in 4..7 and y mod 4 in 2..3 of an aligned 8×4 cell; now and
  then its right half (4×4) or the whole cell. Read again, the same
  wrong bytes; the frame in the cache is right; never on a slot's first
  write; no position twice. The unlocked, lens-alone, read-while-quiet
  and pool-watched variants fail alike.
- **PR #33.** Under `RADV_DEBUG=nodcc` the test passed both runs; a
  plain run between them failed with 45 wrong frames, about the 47 a run
  the old rates give.
- **The analysis** (the fix round's, made from PR #32's logs before
  PR #33 ran). The damage is after the source bytes, in the slot: in
  the GPU's write of level 0 (a buffer-to-image copy from the staging
  belt or path B's buffer, an image copy from path A's import), or in
  every read of it alike. The verdict is about 95 % sure of that, and
  about 75 % that it is the write, since the rate follows the copy's
  source memory (about 3 % from device-local sources, 0.17 % from the
  host-visible belt), which a misread on readback doesn't predict. It
  gives DCC as the mechanism about even odds (50 %): DCC alone explains
  luma only, failure only on a slot's reuse and the content gating
  together, but no known DCC mechanism explains an error unit of 8, 16
  or 32 bytes at the tail of a 32-byte cell inside a 256-byte
  compressed block, why the Rg8 chroma plane, which DCC can compress
  too, never fails, or the rows' profile (most blocks in the first 32
  rows of every 128). It ranks a RADV or GFX11 fault (a driver bug or a
  hardware erratum) first: the decoded bytes, the cache, the belt and
  the copies' sources are right, and frames copied through memory,
  which take no import and no `Copier`, fail too, a twentieth as often.
- **PR #33 against the analysis.** The analysis's own reading of a
  clean `nodcc` run: DCC being on, or something only `nodcc` changes,
  is necessary, but that doesn't show that the slot's DCC is the cause,
  nor which mechanism it is, nor that the fault is the driver's. Not
  known: write side or read side, and driver or hardware. No sync
  validation run has cleared our side yet; the round's other unit
  tightens path A's and path B's hand-over to wgpu anyway.
- **The M1 flake.** Path A's "19 of 2764800 values differ"
  (`zero_copy_matches_copy_path`, odin's H3 run at 0d491ae and M2's at
  0663e05), never explained, is probably this fault.
- A third odin run is queued: `radv_disable_dcc_mips`, `RADV_DEBUG=img`
  and vulkaninfo.

The workaround:

- **No `RENDER_ATTACHMENT` on 8-bit planes.** `GpuFrame::new` makes a
  slot's R8 and Rg8 planes `TEXTURE_BINDING | COPY_DST | COPY_SRC`;
  deep planes (R16F, Rg16F) keep `RENDER_ATTACHMENT`, which the ingest
  pass and their mips draw into. Read in wgpu 30.0.1: wgpu-core adds
  `COLOR_TARGET` of its own only to a texture without `COPY_DST`
  (`conv::map_texture_usage_for_texture`), so none comes back, and a
  plane's lazy clear is a buffer copy now, not a render pass; wgpu-hal
  (`vulkan::conv::map_texture_usage`) then asks Vulkan for
  `TRANSFER_SRC | TRANSFER_DST | SAMPLED` for an 8-bit plane, where it
  asked for `COLOR_ATTACHMENT` too, and for all four for a deep one. Both
  with flags 0, optimal tiling, exclusive sharing and no `pNext`.
- **The RADV rule relied on, recalled, not read.** RADV gives DCC, and
  fast clears, only to images with `VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT`:
  for a single-sample image without a DRM modifier,
  `radv_image_use_fast_clear_for_image_early` is false without that bit
  (unless `RADV_DEBUG=forcecompress`), and `radv_use_dcc_for_image_early`
  gives no DCC where it is false. A later Mesa could compress such
  images; `RADV_DEBUG=img` (below) would show it.
- **What writes a slot's planes now.** Level 0 of an 8-bit plane only
  by copies: the upload's `write_texture` or the belt's
  buffer-to-texture copy, path A's texture copy from the DMA-BUF import
  (`upload_imported`), path B's buffer copy (`upload_from_buffer`), and
  in tests a frame filled on the GPU. Level 0 of a deep plane by the
  ingest render pass, from a scratch texture of integers. Levels 1 and
  on: an 8-bit plane's by the compute pass and a copy (next), a deep
  one's by the render pass as before. What reads them: the projection,
  through the slot's bind group (the viewer, overview frames,
  `StillRenderer` and `render_still`, the export, and the YUV pass after
  it), the mip passes' `textureLoad` of the level above, and readback
  (tests, and Tier 2's checks). Nothing renders into an 8-bit plane.
- **The mips by compute.** `shaders/mips8.wgsl`'s `cs_mip8` reads level
  n − 1 with `textureLoad` and takes each texel's mean with
  `mean_codes`, D31's integer area mean to the nearest code, ties to
  even, now shared with `fs_mip` in `shaders/mips.wgsl`. It packs four
  R8 or two Rg8 codes into a u32, the first in the low byte as a copy
  reads them, into level n's region of a storage buffer, each row padded
  to 256 bytes (`COPY_BYTES_PER_ROW_ALIGNMENT`); a copy then puts the
  region into level n, which the next level's pass reads. The uploader
  keeps one buffer a plane index, a region a level, and makes it again
  when a plane's format or size changes (4.9 MB for a 3840² luma plane,
  whose level 1 is 3.7 MB). `Uploader::record_mips` keeps its signature
  and its place inside the upload's GPU timer span.

Tested on lavapipe (Mesa 25.2.8, LLVM 20.1.2), in `tests/upload.rs`:

- `the_eight_bit_mip_pass_is_the_render_passes_byte_for_byte` makes
  every level of noise NV24 frames (R8 luma and Rg8 chroma at full
  size) at 3840×3840, 1920×1920, 3840×1920, 1001×777, 15×15, 2×1 and
  1×1, each down to 1×1, through the compute pass and through the render
  passes it replaced, into slots made as before (`GpuFrame::renderable`
  and `EightBitMips::RenderPass`, hidden and for tests only: this one,
  the next one's control and `the_bench_sees_a_steps_own_blocks`):
  every byte of every level agrees. Its control, the compute pass with
  each mean truncated, must fail, and is 12776841 bytes off (1381789 of
  them at level 1 of the 3840² luma). 3.3 to 4.5 s.
- `eight_bit_slot_planes_cant_be_rendered_to` checks a slot of NV12,
  NV24, I420, grey, GBRP, P010, 10-bit 4:2:2 and 16-bit grey, before and
  after an upload: 8-bit planes without `RENDER_ATTACHMENT`, deep ones
  with it. Its control, an NV12 slot made as before, must fail at plane
  0 (R8).
- D31's mip tests pass on the compute pass unchanged:
  `eight_bit_mips_are_the_references_code_for_code`,
  `eight_bit_mips_are_exact_at_the_largest_sizes` (16383×2051,
  16384×2049 and 2051×16383, past a u32's sum) and
  `mips_are_area_means_at_odd_sizes`. The goldens pass three runs in a
  row with nothing blessed, so the stored images, and the levels they
  read, didn't move.
- `the_bench_sees_a_steps_own_blocks` now runs on slots and mips made as
  before: on lavapipe, whose one memory type holds both, the mip pass's
  buffer lands in the first step's 128 MiB staging block and keeps it,
  so no later step makes a block and the test would have nothing to see.
- The cost on lavapipe (`upload_bench_smoke`, three runs before and
  after, median GPU ms): 640×320 NV12 ingest and mips 2.76 to 2.20 with
  `write_texture` and 2.27 to 2.10 with the belt; the 320² NV12 pair
  1.26 to 1.01 and 1.25 to 1.08 a frame; mips alone 2.19 to 2.08; P010,
  whose path didn't change, 2.65 to 2.41 and 1.33 to 1.36. No slower,
  within lavapipe's noise; odin's rows (below) are the ones that count.

The guards, on odin:

- `zero_copy_pair_matches_copy` stays strict: byte for byte on every
  slot, path and variant, with no tolerance, retry, skip or allowlist.
  Three plain runs in a row must pass.
- One run under `RADV_DEBUG=img` must show the slots' R8 3840×3840
  6-level and RG8 1920×1920 5-level surfaces with no DCC (the form of
  RADV's print is recalled: an `Image:` block with `width=`, `height=`
  and `levels=`, and a `DCC:` line under a surface that has it).
- The goldens on the RX 7600 (`goldens_on_gpu_match_reference`) and on
  odin's llvmpipe (`goldens_on_host_llvmpipe`) as before.
- `bench_upload_5k7`'s 8-bit rows (at 918d031, D31: the 5.7K NV12
  frame's mips 1.01 ms, the 3840² pair's ingest and mips 0.89 ms a
  frame), its 10-bit rows, which shouldn't move, and its project rows,
  which now sample planes without DCC; and the real-time rows
  (`bench_playback_realtime_5k7_8bit`,
  `bench_playback_realtime_8k_8bit`, `bench_playback_x5_raw`'s P-LOCK
  rows, `bench_x5_8k30_zero_copy_vs_copy`).

Not done, and why:

- `RADV_DEBUG=nodcc` or `radv_disable_dcc_mips` set at start-up: an
  environment stopgap that reaches every image and every Mesa only by
  name, kept for if this doesn't hold.
- An image of our own with compression control set to disabled
  (`VK_EXT_image_compression_control`): outside wgpu.
- RADV may still write a copy into an 8-bit plane through a graphics
  blit, since (as recalled) it picks the engine by whether the format
  can be rendered, not by the image's usage, so this doesn't by itself
  change what writes level 0; it takes DCC off the image, which is what
  `nodcc` changed.

Upstream: a Mesa report is drafted, for Pat to file or not. Its title:
"radv/gfx11 (Navi 33): sporadic wrong 4x2 texel blocks in a mipmapped
R8_UNORM color image after transfer copies". It gives the hardware and
versions above; the image (R8_UNORM, 3840×3840, 6 levels, optimal,
`TRANSFER_SRC | TRANSFER_DST | SAMPLED | COLOR_ATTACHMENT`, exclusive,
six reused in turn); a frame's submission (a barrier, a buffer-to-image
or image copy of all of level 0, then for levels 1 to 5 a barrier and a
render pass that draws level n from n − 1 with `texelFetch`); the
readback; the signature and rates above; what was tried (`syncshaders`
no change, `nodcc` clean from PR #33, `radv_disable_dcc_mips`, `img`
and sync validation to fill in from odin's third run); and a reproducer
without video decode (six such images, a natural 8-bit luma sequence
copied in turn from a device-local buffer, the mips drawn, level 0 read
back and compared, about 10,000 frames with and without `nodcc`). Not
tested: other GFX11 parts, RDNA2, GFX12, Mesa 26.3 or main.

Revisit if: `zero_copy_pair_matches_copy` fails on odin with this in
(DCC was not the mechanism, or not the only one: the analysis's next
experiments, from `RADV_DEBUG=nobinning` to a reproducer without
FFmpeg under sync validation); `RADV_DEBUG=img` shows DCC on a slot's
8-bit plane (a Mesa that compresses images that can't be rendered to);
a deep plane, which keeps `COLOR_ATTACHMENT` and so DCC, shows the
signature (PR #32's wrong frames were all R8, and its perf pair is
8-bit); odin's rows show the compute mips or uncompressed sampling
costing real-time play; or a Mesa with the fault fixed ships.

*Measured on odin at 04d15be (PR #34, 2026-11-11).*
`zero_copy_pair_matches_copy` passed five runs of five (three plain,
one under `RADV_DEBUG=img`, one in hw-test) with 0 wrong frames on
every slot, path and variant, where every default-environment run
before had failed (141 wrong frames over PR #32's three runs, 45 in PR
#33's plain one). Both changes landed together, so whether dropping
`RENDER_ATTACHMENT` (which, by the Mesa rule recalled, takes DCC off)
or the compute mips ended it isn't known. Of the third run queued
above, `RADV_DEBUG=img` and vulkaninfo ran; `radv_disable_dcc_mips`
didn't. RADV's `img` print shows the recalled `Image:` blocks with
`width=`, `height=` and `levels=`, but no DCC line for any image of
that run, not only the slots, so the form of a DCC line is
unconfirmed, the print can't tell these slots from earlier ones, and
the upstream report's `img` blank can't be filled from it. The slots'
surfaces (216 R8 3840² at 6 levels and 216 RG8 1920² at 5) carry flags
0x22410301, whose bit 22 is, as recalled, `RADEON_SURF_DISABLE_DCC`.
odin's vulkaninfo lists `VK_EXT_image_compression_control`. The
goldens and yuv on the RX 7600 pass; `goldens_on_host_llvmpipe` didn't
run. On the RX 7600 the compute mips cost more, where lavapipe found
them no slower: the 5.7K NV12 frame's mips 0.70 ms against 0.62 to
0.63 by render passes (odin's runs from 43abcda to 0663e05; 918d031's
1.01, above, was that one run's and didn't recur), its ingest and mips
1.10 against 1.00 to 1.01 (by `write_texture`), a 3840² pair's 0.95 a
frame against 0.88 to 0.89, 0.06 to 0.10 ms more in all, while P010's
rows, which this didn't touch, came out about 4 % faster in the same
run. The project rows, sampling planes made without
`RENDER_ATTACHMENT`, read 0.22 and 0.77 ms at 1920×1080 and 3840×2160
rectilinear, within the 0.19 to 0.22 and 0.73 to 0.81 odin measured
from 43abcda to 0663e05 (10.6's 0.20 and 0.74 among them).

*Updated 2026-12-04 by D71 (M3.14):* `Columns` writes a slot's planes
only by copies, `upload_placed`'s on the copy path and
`upload_from_buffer`'s buffer copy on path B, never by a render to an
8-bit slot plane (`eight_bit_slot_planes_cant_be_rendered_to`
unchanged). Its RADV half, `zero_copy_lrv_matches_copy`, is pending
odin.

## D78. An independent check on GitHub's runner

*2026-11-12, the review-fix slice, from the review's F098 and F061. Adds
a note to D37.*

What:

- **The workflow**, `.github/workflows/check.yml`: two jobs on GitHub's
  `ubuntu-24.04` runner, each limited to 120 minutes, with read-only
  access to the repository, the checkout's credentials not kept, and a
  run cancelled when a newer one for the same branch starts.
  - **check** installs README's Ubuntu 24.04 packages, Rust 1.97.0 with
    rustfmt and clippy, the MSRV toolchain (1.95, D1), and cargo-deny
    0.20.2 and cargo-audit 0.22.2 (cached by their versions), and runs
    `cargo xtask check` as it is: rustfmt; clippy and its network
    controls; rustdoc and its controls; the MSRV build, required here
    since GitHub sets `CI`; the Tier 1 tests on lavapipe against
    Ubuntu's FFmpeg 6.1; the doc tests; cargo-deny and its controls;
    and cargo-audit (D8). Cargo's registry and target directory are
    cached by the Rust version and `Cargo.lock`.
  - **compat** installs those packages and the ones
    `scripts/build-ffmpeg.sh` lists, builds FFmpeg 8.1.3 and 9.0.2 with
    that script (cached by the script's hash), and runs `cargo xtask
    compat` against both with `--clean`: clippy and a link of the tests
    against each, the two releases of the M3 plan's push rule (4.1 rule
    6, D2).
- **What it can't run.** Tier 2 of either kind (VA-API, Vulkan Video,
  real time, the GUI and `gui_smoke`, Pat's samples); the benchmarks;
  Tier 1 on a real GPU, which odin's hw-test keeps (D37's note); the
  property tests at 100,000 cases; `cargo xtask fit-matrix` (from
  M3.6); and Tier 1 against 8.1.3 or 9.0.2, which compat builds and
  links but doesn't run.
- **Manual until Pat turns it on.** `on:` holds only
  `workflow_dispatch`; a push trigger on `main`, leaving out
  `hw-reports/` (no check reads it), is written out beside it,
  commented. Pushing a file under `.github/workflows/` needs a token
  with the `workflow` scope, so the workflow came in a commit of its
  own, last on its branch, which can be split off if the push is
  refused.
- **The push rule stays the building agent's.** A run here is a second
  run of the same commands on a machine the building agent doesn't
  control. It doesn't replace the full check, compat and property-test
  runs before a push (M3 plan 4.1 rule 6), and nothing waits on it.
- **Only GitHub's own actions**, `actions/checkout` (v5) and
  `actions/cache` (v4), named by major version. Pinning each to a
  commit is a follow-up: no commit hash was at hand offline, and none
  was written from memory.
- **Its test**, `xtask/tests/workflow.rs`, reads the workflow as text
  and holds it to the files it stands for: the check job installs every
  package README's Ubuntu 24.04 section names, compat those and
  build-ffmpeg.sh's, the check job runs `cargo xtask check` alone,
  `RUST_MSRV` is the workspace's `rust-version`, and compat builds
  against 8.1.3 and 9.0.2. Each rule has a control, a doctored copy
  that must fail (D32): README asking for `libfoo-dev`, build-ffmpeg.sh
  asking for `libbar-dev`, the check run with `--no-supply-chain`,
  `RUST_MSRV` 1.94, and compat without 9.0.2.

Why: every gate (the check, compat, cargo-deny and cargo-audit, the
property tests) was run and reported only by the agent that built the
change (F098), and `scripts/check.sh` said it was kept for a CI that
didn't exist (F061).

Considered: a self-hosted runner on odin, which could run Tier 2 but
would hand Pat's machine to a workflow, and is Pat's to decide; the
property tests at 100,000 cases on the runner, left to the push rule
until a run shows what they cost there; third-party actions for the
toolchain or the cache, left out because GitHub's two suffice and each
other action is someone else's code run with the repository's token.

What it costs is Pat's question. GitHub doesn't bill its standard
runners' minutes on a public repository and counts them against the
account's monthly allowance on a private one. A cold run, which builds
FFmpeg twice and fills both caches, is the longest; no run has been
timed yet.

Revisit if: a warm run takes over 60 minutes; Tier 1 flakes on the
runner (lavapipe on GitHub's CPUs, or a timing-bound test); or Pat
wants branch protection, which would make a passing run required
before a merge.

*Updated 2026-12-01 (M3.11's fix round, the heavy set):* the check
job's `cargo xtask check` now leaves xtask's heavy set out (D60's note
of this date): render's `fit_recovery`, cli's `rig_fit_e2e`, export's
`stitched` and the rung 4 end to end tests of the window, the CLI and
agents, so "the Tier 1 tests on lavapipe" above are all of Tier 1 but
those, and the runner doesn't run them. The building agent's push rule
is now `cargo xtask check --merge`, the check and then the heavy set,
so "a second run of the same commands" holds for the check's commands
only. Whether the job should run `--merge` once Pat turns its push
trigger on (the heavy set alone took 404 s here under load, `cargo
xtask heavy`, besides its own builds: D60's note) is Pat's question,
open. Until it is answered `xtask/tests/workflow.rs` holds the job to
`cargo xtask check` alone, and the workflow's header comments, which
say the check job runs "the Tier 1 tests" as the building agent does
before a push, are left as they are: a push of a file under
`.github/workflows/` needs a token with the `workflow` scope (above).

*Updated 2026-12-01 (M3.11's post round):* the orchestrator settled the
question above, for Pat to overrule (M3 plan amendment 13): the check
job stays `cargo xtask check` until Pat turns its push trigger on, and
then it should run `cargo xtask check --merge`. The header comments stay
as they are, a Known issue in PROGRESS.

## D79. The VA-API copy path's stall: a shared VM's page-table gate, and draining VCN before each download

*2026-11-13, the VA-API stall slice (branch `proto/vaapi-drain`), from
odin's PRs #36 to #38. Updates D25, D34, D40 and D41. Each fact about
Mesa, Linux or FFmpeg says where it was read (the file, its version and
its lines) or that it is recalled, not read. Most were read for the
slice's analysis of PR #36, in Mesa 26.2.5, Linux 7.2.9 (whose
`amdgpu_gem.c`, `amdgpu_cs.c` and `amdgpu_sync.c` are v7.2's) and
FFmpeg n6.1, n8.1.3 and n9.0.2.*

The stall:

- **What failed.** `gui_decode_behind`'s run 1 (D40): VA-API with its
  frames copied (`SPHERECUT_ZERO_COPY=0`) on the noisy 5.7K 10-bit perf
  clip, decode behind. On odin at 0b3ab9b it presented 74 to 78 % of
  the UI frames at a UI p99 of 92.7 to 122.3 ms, while the UI's own work
  took 1.4 to 2.1 ms at p95 (D40's note of 2026-11-12).
- **Where.** odin: an RX 7600 (Navi 33, discrete), Fedora 44, kernel
  7.2.9, Mesa 26.2.5 (radeonsi's VA-API driver and RADV, from RPM
  Fusion's freeworld packages), libva 2.23.0, FFmpeg 8.1.3, mutter and
  gnome-shell 50.5 (`hw-reports/stall-followup-2026-11-12/report.md`,
  section 1).

The mechanism, link by link:

1. **The window waits for the compositor** (established). In every gap
   the UI's main thread sleeps in winit's `epoll_pwait`: over PR #36's
   112 gaps of 95 ms or more it spent 12,182 ms there and 176 ms
   runnable, and none had 50 ms in `AMDGPU_CS`
   (`hw-reports/stall-2026-11-12/report.md`, section 3). winit 0.30.13
   sends no redraw while a frame callback is pending (read,
   `wayland/event_loop/mod.rs:486`), and egui-wgpu 0.37.0 asks for one
   right before each present (read, `src/winit.rs:787`). So a gap is
   our frame shown late.
2. **Each download frees a staging buffer of the whole frame** (read;
   where in the download, inferred from timing). FFmpeg 8.1.3 maps a
   VA-API frame for reading, so each download runs `vaCreateImage`,
   `vaGetImage`, `vaMapBuffer2`, the copy and `vaDestroyImage` (read,
   `hwcontext_vaapi.c` 824-1000). In Mesa 26.2.5, `vaGetImage` copies
   the surface plane by plane (`va/image.c` 541-571) through a linear
   staging texture, which a VRAM surface on a discrete GPU always takes
   (`radeonsi/si_texture.c` 2160-2161). Plane 0 carries the planar
   format (1538, 2040-2041), so its staging is the whole 5760×2880 P010
   frame, 47.46 MiB. A multi-plane allocation is bound `SHARED`
   (1488-1493), which keeps it out of pb_cache (`si_buffer.c` 84-87,
   `winsys/amdgpu/drm/amdgpu_bo.c` 1513-1524), so the staging is
   destroyed when it is unmapped, with a `GEM_VA` UNMAP without
   `AMDGPU_VM_DELAY_UPDATE` (`amdgpu_bo.c` 245-262). Measured in PR #36:
   decode-v0 made 1.01 buffers and 1.99 VA operations a download, and
   32 of A-1's 39 up-steps of GTT use were 47.5 MiB.
3. **The unmap gates every later submission in the process's VM**
   (likely). In Linux 7.2.9 such an unmap calls
   `amdgpu_vm_clear_freed(adev, vm, &vm->last_update)` (read,
   `amdgpu_gem.c` 779-787). The clearing job waits for the fences on
   the VM's root that the VM owns (`AMDGPU_SYNC_EQ_OWNER`,
   `amdgpu_vm.c` 1550-1597, `amdgpu_sync.c` 216-219), which every
   submission of the VM adds, VCN's decodes among them (`amdgpu_cs.c`
   298, 1344-1361), and every later submission waits for
   `vm->last_update` (`amdgpu_cs.c:1195`). The kernel gives a drm file
   one VM (read, `amdgpu_kms.c` 1435-1475, v7.2), and radeonsi and RADV
   share one drm file through libdrm's deduplicating initializer (read,
   Mesa 26.2.5 `amdgpu_winsys.c` 476-482; measured: fdinfo showed one
   client with gfx, compute and enc in every VA-API arm). So the
   window's next frame waited for every VCN decode queued when
   radeonsi freed the staging.
4. **The compositor shows a frame once its GPU work is done**
   (recalled, not read: mutter's source wasn't read). D41 measured the
   same behaviour of this compositor through another route.

PR #36 tied the gaps to the free by timing: in A-1, 49 of the 50 gaps
of 40 ms or more began −2 to +13 ms after decode-v0 began its GPU wait
right after the free, and all 50 ended 0 to 20 ms after that wait
ended, while the wait for the same VCN work just before the free, as
long, preceded none of them (0 of 31). PR #37 measured the gate on the
GPU itself, with the gate probe (`render::GateProbe`,
`SPHERECUT_GATE_PROBE=4`: a 256-byte clear on the viewer's queue every
4 ms, timed to wgpu's work-done callback). With the drain off, its jobs
took 0.94 ms at p50, 97.59 ms at p99 and 149.01 ms at most, every gap
of 40 ms or more had a job submitted in its first 20 ms (those took
58.0 ms at p50), and each gap ended 1.7 ms at p50 after the last job
before it completed; under `WAYLAND_DEBUG` a frame callback in a gap
was done 0.9 ms at p50 after a probe job completed. With `download`
the probe's p99 was 4.09 ms and its maximum 7.08 ms. Under strace,
decode-v0 freed buffers at about the same rate either way (147 and 132
`GEM_CLOSE`s in 20 s in G-A and G-Ad, 22 and 24 of them right after a
`GEM_VA`), but the main thread's waits of 40 ms or more fell from 57 to
0. The free still happens; it no longer finds anything to wait for.

Why a drain works (read in Mesa 26.2.5): `vaEndPicture` hands the
picture's VCN job the surface's fence (`out_fence = &surf->fence`,
`va/picture.c:397`), radeonsi's decoder flushes the job with it
(`mm/si_video_dec.c:1389`), and `vaSyncSurface` waits on that fence
(`va/surface.c` 154-208). So syncing every surface a decoder has
used waits for every picture it has queued.

What (the modes are `VaapiDrain`, set by `SPHERECUT_VAAPI_DRAIN`):

- **`download`, the default.** Before each download a VA-API decoder
  calls `vaSyncSurface` on every surface it has handed out a frame of,
  then copies. The stage `drain` times it, a sync of 0.5 ms or more
  counts as a surface waited for, and a sync that fails forgets its
  surface. `DecodeStats::last_download_ms` is the copy alone.
- **`picture`.** Also after every packet sent, which keeps about one
  picture queued at a time, path A's decoders included. A mode to
  compare against.
- **`off`** (or `0`). As before the slice: no libva lookup, no surface
  noted, no drain timed.
- **The surfaces.** FFmpeg 8.1.3 and 9.0.2 decode VA-API into a pool
  that grows as needed (`initial_pool_size = 0`, read in n8.1.3 and
  n9.0.2 `libavcodec/vaapi_decode.c:629`), whose frames context lists
  no surfaces (`surface_ids` NULL and `nb_surfaces` 0, read in
  `hwcontext_vaapi.c` 541-569 and 645-660). So the decoder notes each
  frame's surface (`data[3]`, FFmpeg's own rule, read in n8.1.3
  `hwcontext_vaapi.c:840`) as it comes out, in a `SurfaceSet` of at most
  64 that forgets the oldest past that (counted as `overflow`) and holds
  the frames context while it keeps any of its surfaces. Once the pool
  has grown the set is the whole pool; a surface added while it grows
  can be missed by one download.
- **libva.** `vaSyncSurface` is looked up once in the libva the process
  has already loaded (`dlopen` with `RTLD_NOLOAD`, then the global
  scope), so the lookup never loads a library; where there is none,
  nothing drains, and the smoke document's `unavailable` counts the
  decoders. The display is read through ffmpeg-sys-next 9.0.1's binding
  of `AVVAAPIDeviceContext` (read: its `hwcontext_wrapper.h` 63-66 and
  `build.rs` 1621-1632 and 1867), which is the same struct in 6.1,
  n8.1.3 and n9.0.2 (read); that FFmpeg installs the header even when
  built without VA-API is recalled.
- **Threads.** libva calls on one display may come from several
  threads. FFmpeg already calls `vaSyncSurface` on this display from
  the decode thread before every download (read at line 866 of a local
  copy of `hwcontext_vaapi.c`, in `vaapi_map_frame`, whose FFmpeg
  version wasn't recorded). Mesa 26.2.5 takes `drv->mutex` to look the
  surface up and the context's mutex for the wait (`va/surface.c`
  168-206), and `vaEndPicture` sets the surface's fence under
  `drv->mutex` (`va/picture.c` 304-397). A hardware decoder runs one
  thread (D3), so none of this decoder's decodes changes a surface's
  fence while the drain waits on it. How Intel's and NVIDIA's VA-API
  drivers lock is not read; the drain is the default on every VA-API
  device.

Where it applies:

- **The player**: `PlayerConfig::vaapi_drain`, from the variable, which
  the decode worker puts in each `VideoRequest`. So the viewer, the
  smoke run (`gui_smoke`, `gui_decode_behind`) and the headless playback
  benchmarks drain. On odin the window reaches VA-API's copy path only
  where VA-API is chosen (the Settings window's decoder, or
  `--smoke-decoder vaapi` as `gui_decode_behind`'s run 1 does) or is
  the only kind whose check passes for the stream's format, since
  `Auto` takes Vulkan Video on a discrete GPU (D34) and plays it on
  path B (D25); on huginn VA-API copied is the default path. A frame
  path A
  fails to export (a CPU conversion, layers that don't match, a left or
  top crop, a failed map) is downloaded by its decoder and drains;
  exported frames don't. One the upload thread downloads after the GPU
  refused its import doesn't drain, and the next opens download in the
  decoder and drain.
- **The window's exports**, which decode VA-API on the window's render
  node with downloads (`Decoder::Auto`, `HwOutput::Download`), in the
  window's process: `ExportJob::vaapi_drain` takes the player's mode.
- **Not `frame`, `render` or the agents' tools.** No window shares
  their process's VM, so a drain would only cost them speed.
  `VideoRequest::default` and `ExportJob::new` are `off`, whatever the
  variable says, and so are synth's stream reads and doctor's checks.
- Software and Vulkan Video decoders never drain.

The choice, and what it costs:

- **PR #37** (`hw-reports/stall-followup-2026-11-12/report.md`, at
  6675318, 22 runs interleaved in one session). Run 1's arms, three
  runs each:

  | arm | presented | UI p99 ms | passes of 95 ms or more; of 40 to 95 ms a second | frames shown | drain p50 / p95 ms | download p50 ms |
  |---|---|---|---|---|---|---|
  | `off` (A) | 0.760 to 0.795 | 92.9 to 103.2 | 18 over 37.5 s; 3.20 | 119 to 125 | none | 150.3 to 155.5 |
  | `download` (Ad) | 0.996 to 0.997 | 18.0 to 18.4 | 0 over 57.0 s; 0.00 | 109 to 113 | 76.4 to 92.3 / 139.9 to 154.6 | 68.4 to 68.8 |
  | `picture` (Ap) | 0.993 to 0.996 | 17.7 to 18.2 | 0 over 57.0 s; 0.00 | 81 to 85 | 181.0 to 183.8 / 251.5 to 256.3 | 68.7 to 69.1 |

  The official `gui_decode_behind` failed run 1 with the drain off
  (0.75 presented, p99 110.3 ms) and passed with `download` (0.995,
  18.4 ms). `download` met every rule the analysis set before the run:
  0.95 presented or more in each run, at most 2 passes of 95 ms or
  more over 30 s covered or more, under 0.5 passes of 40 to 95 ms a
  second, a p99 of 25 ms or less in at least 2 runs, the official test
  passing, and at least 0.8 of `off`'s frames shown. It showed 0
  passes of 95 ms or more in 57.0 s, 0.00 of 40 to 95 ms a second, a
  p99 of 18.0 to 18.4 ms in all three runs and a mean of 110.3 frames
  shown against 0.8 × 122.7 = 98.1. `picture` met all but the last
  (82.7); no official test ran with it, so the report read that rule
  off `download`'s run.
- **PR #38** (`hw-reports/stall-tier2-2026-11-12/report.md`, at
  6675318, every call with `SPHERECUT_VAAPI_DRAIN=download`):
  `gui_decode_behind` passed 3 of 3, run 1 presenting 0.994 to 0.995
  at a UI p99 of 18.1 to 18.5 ms, still behind (0.17 to 0.18 of the
  frames expected shown), its drain 96.2 to 107.6 ms at p50. The whole
  Tier 2 passed 59, failed 0 and skipped 1, against 56, 1 and 1 at
  0b3ab9b (`hw-reports/odin-0b3ab9b4d0.md`). `gui_smoke` (Vulkan,
  nothing drains), the zero-copy tests and
  `vaapi_render_matches_software` passed as before.
- **The cost.** VCN no longer decodes while the frame is copied, so
  where VA-API's copied decode is behind, fewer frames are shown. In
  the window's run 1, 109 to 113 frames against `off`'s 119 to 125 in
  the same session (0.90 of its mean). In the headless VA-API row of
  `bench_playback_realtime_5k7_10bit` (PR #38), 4.00 frames a second
  shown in real time against the reference's 6.00, 0.67 of it, under
  the 0.8 the build brief set, with the download 64.83 / 67.07 ms at
  p50 / p95 against 153.57 / 196.56, the drain 103.89 / 127.68 ms, and
  no UI tick missed (PR #37's headless arms: 6.00 off, 5.00 `download`,
  4.00 `picture`). `bench_seek_latency`'s VA-API rows came within
  −0.0 to +12.1 % of the reference, but they opened their decoders
  without the drain, as `frame` does (`VideoRequest::default`; the
  variable sets only the player's), so that is the spread of undrained
  seeks between runs, not the drain's cost: the drain's cost on a seek
  is not measured yet, and the brief's "within +15 %" for it is not
  met, only untested. The bench's `VA-API drained` rows (a9a2f2b)
  measure it beside the undrained ones from odin's next run.
- **Pat's question.** Whether to accept that cost was put to Pat on
  2026-11-13: `download` by default; `download` by default and a
  separate decode process later; or the drain opt-in, as the prototype
  had it. `download` is the working default until Pat answers.

Considered:

- **`picture`**: the window as good, but fewer frames shown (above),
  and it still leaves path A's gaps (below).
- **A persistent VAImage with recycled memory** (PR #36's arm D, which
  stood for it): downloads of 45 ms, and gaps unchanged (4.0 to 4.3 of
  40 to 95 ms a second), since `vaGetImage` frees the same staging.
- **Pacing downloads against the present, or chunking them**: a gate
  lasts 3 to 11 refreshes and starts at an unmap the UI can't schedule.
- **A separate decode process**: its own drm file and VM, so its frees
  never wait for its VCN work in ours (PR #36's arm L, a second VA-API
  process, presented 0.97 to 0.99) and no throughput is lost; but it is
  large: IPC, a frame transport (memfd or DMA-BUF over `SCM_RIGHTS`),
  seeks and cancels across it, its crashes, and one cache budget over
  two processes. It is the fallback if Pat wants the throughput back.
- **Avoiding VA-API's copy**: odin already plays Vulkan Video on path B
  by default; huginn has no Vulkan Video H.264 or HEVC in Fedora's Mesa
  (`docs/perf.md`), and software is heavy on the CPU.
- **Raising VCN's clocks** (load, or sysfs): needs root, or burns power.
- **A Mesa change** (keep multi-plane staging in pb_cache, or bind
  staging without `SHARED`): outside our control, and worth reporting.
  `DELAY_UPDATE` alone would only move the clear to `GEM_CLOSE`;
  whether later page-table jobs would then queue behind it is recalled,
  not read.

Tested, in Tier 1 (lavapipe and software decode; no VA-API device):
the variable's parsing, with the unset, empty and unknown values
`download` and `VideoRequest::default` `off`; `SurfaceSet` (each
surface once, in order, a new frames context clears it, at most 64
with the overflow counted, the context held); `drain` with a recording
fake and a fake clock (each surface once, in order, waits and errors
counted, a failing surface forgotten, an empty set makes no call); the
loader never loads libva (`/proc/self/maps` before and after); the
binding's layout; a frame's surface is its `data[3]`; `drain_on`'s
table (VA-API only, path A's downloads included); a software decode
asked to drain records nothing; the engine's drain stage and counters
from a fake backend, with `unavailable` counted per decoder; the
probe's period and its wait at a closed submit gate; the smoke
document's drain and probe blocks, the overlay's drain line and the
GUI report; the window's exports and the export pipeline's request
carrying the mode; and `bench_seek_latency`'s rows asking for the
drain they are named for. Each has a control that must fail.

What stays open:

- **Path A's gaps.** Neither mode fixes them: with path A, 1.86 passes
  of 40 to 95 ms a second without a drain and 1.25 with `picture`,
  presenting 0.82 to 0.85 at a UI p99 of 57 to 64 ms (PR #37's B and
  Bp). RADV maps every DMA-BUF import afresh and unmaps it without
  `DELAY_UPDATE` (read, Mesa 26.2.5 `radv_amdgpu_bo.c` 33-80, 368-394,
  885-934), which is one likely cause (D25's note). Path A stays
  opt-in; an import cache, or another fix, is a slice of its own.
- **huginn.** VA-API copied is its default path, and nothing there is
  measured: whether a download frees a staging buffer at all (on an
  APU radeonsi reads through staging only from VRAM or write-combined
  GTT, read in `si_texture.c` 2158-2165, and makes a texture linear
  after 10 transfers, 2138-2146), whether the gate shows, and what the
  drain costs (a 3840×1920 VA-API copy ran at 301 fps headless there).
  There the drain's cost also falls on a gated row: `Auto` picks
  VA-API copied, so the gated runs of
  `bench_playback_realtime_5k7_8bit` and `_10bit` (0 dropped, every
  unthrottled second at 35.96 fps or more, D42) drain by default,
  where on odin the drain ran only in a recorded row. If that gate
  fails there, a run with `SPHERECUT_VAAPI_DRAIN=off` tells the drain's
  cost from a decode regression. huginn's next run takes the probe with
  the drain off and on, a GUI row (`gui_decode_behind`) and the
  headless rows.
- **A locked pair.** Its two VA-API decoders share one `VADisplay` (one
  device per kind, D30), and each drains only its own surfaces, so one
  lens's download can find the other's pictures queued. Not measured:
  odin plays an X5 pair on path B.
- **Mutter.** Its version (50.5) and the protocols Spherecut binds
  (fifo, commit timing, linux-drm-syncobj, presentation) are recorded
  now (PR #37); that it shows a buffer only once its fences signal is
  still recalled.
- **Warm-up.** A surface added while the pool grows can be missed by
  one download, which leaves at most one gate.
- **Unmaps outside our download**, such as pb_cache's expiry after
  500 ms or a bitstream buffer resized in warm-up (Mesa 26.2.5
  `mm/si_video_dec.c` 42-70), aren't drained; PR #37's `download` runs
  had no gap of 40 ms or more in 57 covered seconds.
- **A VCN hang** blocks `vaSyncSurface`, as it blocks `vaGetImage`.
- **No Tier 2 gate checks the drain itself**: run 1 requires downloads,
  not drains, and `gui_smoke` doesn't check that nothing drains on
  Vulkan; the reports show both.

Revisit if: Pat answers otherwise; huginn shows a gate the drain
doesn't clear, or a cost there that matters; the drained seek rows come
out more than 15 % slower than the plain ones; a locked VA-API pair
misses refresh; path A becomes a default anywhere; a Mesa caches
multi-plane staging or unmaps it with `DELAY_UPDATE`; a kernel stops
making later submissions wait for a freed range's clearing; or
FFmpeg's VA-API decode returns to a pool that lists its surfaces.

*Updated 2026-11-14 (M3.7's last unit, PR #39):* the drained seek rows
have run. odin's `bench_seek_latency` at acd9d6f (PR #39,
`hw-reports/stall-confirm-acd9d6f/`, 4 of 4 passed in 1302 s) put each
VA-API row beside its drained twin, the median and p95 of three runs
each. Drained keyframe seeks came out 14 to 30 % slower at the median
and 13 to 18 % at p95: 4.98 against 4.36 ms on the X5's LRV (1664 × 832
H.264; 1.14, and 5.41 against 4.78 ms at p95, 1.13), 28.07 against 21.61
ms on the X5's 3840² HEVC stream (1.30; 41.91 against 35.61 ms, 1.18)
and 58.63 against 49.20 ms on the noisy 5760 × 2880 HEVC clip (1.19;
64.83 against 55.94 ms, 1.16). Exact seeks came within 2 to 8 % (1.05,
1.03 and 1.08 at the median). A drain costs a seek about 0.6 to 9.5 ms,
which weighs most on the short keyframe seeks; Vulkan Video's keyframe
seeks took 3.61, 16.43 and 44.46 ms at the median on the same files. So
this entry's 15 % line is crossed, by the keyframe rows on the X5's
stream and the 5.7K clip at the median and at p95. The same run passed
`gui_decode_behind` (its VA-API run presented every UI frame expected,
rounded, at a UI p99 of 18.6 ms, with 101 frames drained at 108.0 /
141.0 ms p50 / p95), which passed twice more on its own, 3 of 3 (99 % of
the UI frames expected at a UI p99 of 18.9 and 18.5 ms, with 108 and 106
frames drained), and `gui_smoke`'s five runs on Vulkan with no frame
drained, and the realtime 10-bit VA-API row showed 4.00 frames a second
in real time (3 to 9 a second), with the drain at 110.52 / 132.27 ms and
the download at 66.49 / 67.97 ms at p50 / p95. `download` stays the
default: the gate it clears falls on every frame the window shows while
decode is behind, and the seek's cost falls on a wait the window already
shows. A follow-up could skip the drain on a seek's landing download,
which would leave that one download to the gate; it is neither built nor
measured. The choice is Pat's, with the card of 2026-11-13, which asks
whether to accept the cost.

## D80. An LRV opened alone: shown flat, no project, its master offered

*2026-12-04, M3.14. New scope: the plan's LRV lines (3012-3014, 1031,
4443-4445, 5225, 2897 and 4748-4749) say what an LRV holds and that
export and agents read the master, and give no rule for an LRV opened
by itself (M3.14's design, question 3). Beside D71.*

What, as `crates/app` has it:

- An Insta360 LRV opened alone, known by its name alone
  (`proxy::lrv_by_name`, `LRV_…_01_NNN.lrv`, with no read, so the UI
  thread may ask), is shown flat with both halves of its one picture
  side by side, as the raw view shows a file it can't stitch
  (`AppState::raw_view`'s arm for an LRV with no project).
- No project is made of it: `take_step`'s `Pending::Open` starts no
  making for an LRV's name.
- A Lenses notice, headed "A camera's LRV: its two lenses side by side"
  (`Notice::lrv_lenses`, since the fix round; it read "A camera's raw
  file: its 2 lenses side by side" before), says why: "an LRV: a
  recording's low-resolution copy, its two lenses side by side"
  (`LENSES_PROXY`), raised from the probe
  job's answer (`proxy::found_notice`, `Found::Lone`) whatever the
  proxies setting. With its master beside it and verified as the file
  it was made from, the notice has an "Open the master" button
  (`OPEN_MASTER`, `NoticeAction::OpenMaster`), which opens the master
  as File ▸ Open does (`AppState::open`), a new project of the
  master's, with the proxy as D71 has it; otherwise no button, and the words add "its
  master isn't beside it, or isn't verified as the file it was made
  from" (`LONE_NO_MASTER`).
- Held by W5, `an_lrv_opened_alone_is_flat_and_offers_its_master` in
  `crates/app/tests/proxy.rs`: the LRV beside its master shown flat
  with no project, the LRV's head and the button, which opens the
  master; `lone_lrv()`,
  an LRV with no master, with the longer words and no button; its
  control, the master opened directly, makes a project. Its planted
  fault, `take_step` making a project of an LRV's name too (`if true`
  for `if !crate::proxy::lrv_by_name(&path)`, M3.14's unit (d)), fails
  it at its first check: "a project is open, of … as one equirect
  picture".
- A project saved before M3.14 whose media is an LRV opens as it did,
  not as this entry shows a lone LRV, a Known issue.

Why: an LRV is a copy of its master's lenses at 832 a lens, so a
project of it would stitch and export the copy where the master is the
record (D71: never for export or agents), and the window has no rule to
make a project of one side by side picture. Showing it flat says what
it is, and the button takes Pat to the file that should be opened.

Considered: the narrower form, flat with the notice and no button (no
`OpenMaster`, `OPEN_MASTER` or W5's button legs), which M3.14's review
weighed and did not take (its settlement S2: the button appears only
for a master `look` verified, opens it off the UI thread, and W5 holds
it with a control each way), and which Pat may still choose: the change
is the action, its words and its arm in notices.rs, the arm in
reframe.rs, `lone_notice` with no action, look's companion check for a
lone LRV, and W5's button legs; a project of the LRV
stitched through the master's table geometry; refusing the file.

Revisit if: Pat wants the lone LRV handled otherwise; another camera's
proxy (M3.18's, M3.19's) is a file that can be opened alone; or a
project of an LRV is wanted, for a take whose master is lost.

## D81. AMD's VA-API encoders left alone: exports encode in software there

*2026-12-10, odin's owed hardware rows (the M3 stack at 70bf6c3). New
scope: no plan line covers a driver that hangs the GPU. Beside D30, D56
and the M2 plan's section 8.3. Widened the same day: its first form
(b4ce47c) left only AV1 alone; plain FFmpeg then hung odin's VCN with
HEVC and with H.264 too.*

What, as `crates/media` and `crates/export` have it:

- On a render node whose GPU sysfs names as AMD's (`hw::Sysfs::vendor_of`,
  PCI vendor 0x1002, read from `class/drm/renderD<n>/device/vendor`, a
  link to the node followed), nothing is encoded on VA-API
  (`hw::vaapi_encode_off`, its words `hw::VAAPI_ENCODE_OFF`) unless
  `SPHERECUT_VAAPI_ENCODE` is `1`. A GPU sysfs doesn't name, and other
  vendors' GPUs, are left to the encoders as before. Decoding, on VA-API
  and on Vulkan Video, is untouched.
- Doctor doesn't run its encode checks there: each is `not_tested` with
  those words (`doctor::left_alone`), so export's `auto` names the
  software encoder for every format (`export_encoders`: libx264, libx265,
  libsvtav1), and hw-test's doctor after each group no longer touches
  an encoder.
- Export's `auto` passes the VA-API encoder over with `fallback`
  `hw_unsupported` and those words, for every codec and before AV1's
  padding (`Encoders::choose`, from `prepare`); `--encoder vaapi` is
  refused as the hardware's, `hw_unsupported`, exit 3. The window and
  agents' renders go through the same `prepare`.
- The Tier 2 tests that ask for VA-API's encoders by name skip with
  those words (tier2_export's `require_vaapi_encoding`; `mcp_render_vaapi`
  and the tests that read doctor's checks skip as before when doctor
  finds no encoder); rung 4 leaves out its VA-API exports, saying so;
  `bench_export_pair_decode` runs its gated rows without the encode
  beside them, and doesn't probe the encoder.
- Held by `hw::tests::vaapi_encoding_is_off_on_amd_gpus_unless_asked_for`
  (the fake sysfs's AMD, Intel and unknown nodes, the link, the
  variable's values, the words naming each encoder; its control, Intel's
  node taken for AMD's),
  `doctor::tests::every_format_is_left_alone_where_vaapi_encoding_is_off_and_export_takes_software`
  (its controls, each format on VA-API with the encoders on) and
  `job::tests::nothing_goes_to_vaapi_where_it_is_off` (its controls,
  auto passing each encoder over with them on). Both of the last fail
  with the rule put back to AV1 alone. That `encode` calls `left_alone`
  once the device has opened is checked only on hardware: odin's doctor
  shows every VA-API encode cell `-` with the words.

Why: on 2026-12-10 odin (RX 7600, VCN 4; Linux 7.3.4, Mesa 26.2.7 from
RPM Fusion, VCN firmware revision 55) hung its video engine four times
in doctor's VA-API checks, and on 2026-11-29 once in `tier2_gui`'s
doctor probe (with a VCN page fault). Each core dump read (four: three
of 2026-12-10's and 2026-11-29's) has the main thread in
`vaDestroyContext` under `avcodec_free_context` of av1_vaapi, dropped by
`hwprobe::encode_one`, and radeonsi's submit thread aborting on the lost
context; one had Vulkan hidden, so VA-API alone hangs. With AV1 left
alone (b4ce47c), doctor ran 20 times clean, and 16 Tier 2 groups that
encode nothing passed; then `bench_export_4k30_from_insv` (the X5's pair
decoded on Vulkan Video, encoded by h264_vaapi) hung the engine with VCN
write faults at pixel-like addresses, and plain `ffmpeg` showed it isn't
Spherecut's: one process decoding the pair on VA-API and encoding it
with h264_vaapi hung on its first run (ring reset), and hevc_vaapi
encoding software-decoded frames hung on its first run with the same
VCN page fault as 2026-11-29's, a failed ring reset and a whole-GPU
reset that took the desktop session. h264_vaapi on software-decoded
frames ran 5 of 5 clean, and every decode alone, VA-API's or Vulkan
Video's, ran clean throughout. In all, eight hangs (2026-11-29 and
2026-12-10), four of them whole-GPU resets, three of which ended Pat's
desktop session. odin's runs
before its update of 2026-11-27 (Linux 7.2.9, Mesa 26.2.5, firmware
revision 34) had none. Pat chose to stay on current kernels and have
Spherecut work on them. On odin, in plain FFmpeg, the pair decoded on
the GPU and encoded at 3840×1920 by libx264's medium preset ran at 23.8
frames a second (libx265's fast preset at 16.5), against h264_vaapi's
37: exports below real time, but no GPU reset.

Considered: AV1 alone (b4ce47c; HEVC and H.264 hung after it); H.264 on
VA-API kept where the decode is in software (5 of 5 clean, but H.264
hung beside VA-API's decode, and one hang ends the session: too few runs
to trust); blocking only the versions seen (no fixed version is known);
running encodes in a child process (it would survive Mesa's abort, not
a GPU reset that ends the session); Vulkan Video encoding (RADV's
h264_vulkan; never run on odin, and the same VCN); odin back on Linux
7.2.9 (Pat's choice was against it).

Revisit if: a Mesa, kernel or firmware change is shown to fix it (with
`SPHERECUT_VAAPI_ENCODE=1` on odin: doctor 40 times in a row, then the
two plain-FFmpeg runs that hung on their first tries, kept with PR 42's
hardware reports as iso2's stage 2 and iso3's hevc_vaapi, 20 times
each); an upstream report is answered; or
another AMD GPU (huginn's 8060S) runs them clean, which would narrow the
rule to VCN 4.

## D100. M4's maths in a crate of its own, and the IMU read by our own code

*2026-12-01, M4.0 (`docs/design/m4-plan.md` sections 1, 10 and 13). Numbering:
M4 takes D100 upward and M3 keeps D80 to D99, agreed between the two threads
working in parallel on 2026-12-01.*

- `spherecut-motion` (new) holds gyro integration, gravity fusion, heading,
  the modes and their smoothing, sync and the synthetic IMU: `f64`, glam, no
  I/O, no FFmpeg, no GPU. It doesn't depend on `spherecut-camera`, nor camera
  on it; whoever uses both (playback, agent, cli) joins them.
- Record 3 is read by `camera::insta360::imu`, our own module (the X5's raw
  form is a 20-byte item), not by telemetry-parser (git sources are
  forbidden, crates.io's 0.2.x predates the X5: D62) and not by
  gyroflow-core (its GPL-3.0 is compatible, but it brings its own GPU stack
  and file readers). Where M4 takes a method from Gyroflow or the literature
  it cites it. This closes the Open item on telemetry-parser for M4.

*Updated 2026-12-01 (amendment 1):* the library still doesn't depend on
camera, but `spherecut-motion` has camera and sphere as dev-dependencies,
for the Tier 2c tests that read Pat's takes (`tests/tier2_samples.rs`).
The join callers make is `motion::ClipMotion` plus camera's
`FrameClock::imu_time_s` and `ImuModel::of`.

## D101. Frames: body, rig, world and display, and the stabilisation rotation

*2026-12-01, M4.0 (m4-plan section 4).*

`C(t)` is world from rig, from the IMU through `M` (rig from body, a constant
per camera model kept as data with its evidence, D107). The mode picks the
target `T(t)` (world from display); the stabilisation rotation is `S = T⁻¹ C`
(display from rig), and the renderer samples the source at `S⁻¹ · d_display`
before the view, so Off (`S = I`) is M3's picture exactly and the view's keys
are untouched. One `S` per output frame at its exposure time; rolling shutter
is M9's. Instead of: folding stabilisation into the view's keys, which would
make every keyframe edit fight the IMU.

## D102. Gravity fusion: forward and backward, tilt only, trusted adaptively

*2026-12-01, M4.0 (m4-plan section 6).*

A complementary filter on quaternions, run forward and backward over the
clip and averaged, so it has no lag; it corrects tilt only (the error is
projected onto the horizontal plane, so gravity never moves heading). Its
gain is the product of three weights (|a| within 0.15 g of 1 g, |ω| under
6 rad/s, the reading within 10° to 30° of the gyro's up) and stays 0 for
0.25 s after freefall or a landing. The gyro's bias is the median over still
spans (0.5 s under 1.5 °/s at 1 g). Instead of: an EKF (more state to tune
and test for the same offline answer) or fixed gains (which bend the horizon
in a toss or a spin).

*Updated 2026-12-01 (amendment 1):* as built in M4.3 and its fix round
(m4-plan amendment 1, items 13 to 23). The projection onto the horizontal
plane is a no-op, since the world error `(R â) × Y` is horizontal by
construction; it stays as a guard. The two passes are combined by tilt
only (the midpoint of their ups, the forward pass's heading), because a
whole-orientation slerp halves every heading change, and each pass starts
from a converged tilt. The agreement weight reaches 0 at 15°, not 30° (the
0.4 g car turn leaned 10.2° with 30°, 0.35° with 15°). The hold-off is
triggered by a raw reading under 0.5 g or over 1.5 g, not by the magnitude
weight reaching 0, which a walk's bob does every step. A pass locked out
by the agreement weight re-levels from gravity at a reading settled on 1 g
for 1.5 s, but only with a reason to doubt itself (a gyro axis at 1000 °/s
or more, a long gap, or nothing trusted for 10 s), since a sustained
acceleration down a slope can read exactly 1 g at twice the slope. Still
spans allow |a| within 0.05 g of 1 g; the bias is the median read within
its quantisation bin (take 008: (−0.1335, 0.0239, 0.0569) °/s). Without a
still span the refit is solved only along directions the clip observes
(eigenvalue at least 0.1 of the sample count) and repeated up to three
times, which took the noiseless walk's spurious 0.026 °/s about the
vertical, and Lock's 1.49° drift, to 0.005°. The car turn's 2° holds only
from about 0.35 g up: gentler sustained turns lean 5° to 11°.

## D103. Heading from rates, so the horizon holds through flips

*2026-12-01, M4.0 (m4-plan 7.2).*

Heading is the integral of the rotation rate about the world's vertical,
pulled towards the lens's facing heading (time constant 4 s) only where that
is defined (more than 30° from vertical) and the camera upright. Instead of:
heading from the forward vector (undefined looking up or down, a 180° jump in
a front flip) or the twist about Y (undefined whenever the camera is upside
down).

*Updated 2026-12-01 (amendment 1):* the heading is `−∫ (C ω_r) · Y dt`,
the rate about the world's down axis in sphere's yaw sense; the plan's
sign turned Follow against the pan (2.28 rad off after 2 s of a 1 rad/s
pan). The pull's gain grows with the gap, `(w/τ)(1 + (e/10°)²)`, because on
take 009 the gap after the flips was 40° to 59° for about 5 s, not a slow
drift; its p95 at full weight is now 13.3° (40.3° with the linear pull).
The start heading is the facing heading wherever the lens is more than 30°
from vertical, upright or not, so an inverted mount no longer shows the
scene behind the lens.

## D104. Modes: Off, Lock, Follow heading, Free; one smoothing time per clip

*2026-12-01, M4.0 (m4-plan 7.1, 7.3).*

Lock: level, a fixed heading. Follow heading: level, the heading smoothed by
a zero-phase Gaussian on the unwrapped heading. Free: the orientation's
weighted Karcher mean, not levelled. One smoothing time (default 1 s), a
heading offset and an optional max correction per clip. Instead of: smoothing
Euler angles per axis.

*Updated 2026-12-01 (amendment 1):* Free's Karcher mean is iterated to
convergence (a step under 1e-10 rad, at most 32), since one step is 0.9°
off at a 90° spread and a switched step count makes the picture jump. A
window that turns more than about 360° has no continuous mean of logs, so
far samples enter by their integrated rotation path, and σ is narrowed per
frame where that path spreads across two axes (take 009 at σ = 10 s: 4.6°
a frame against 10.9° before and the camera's 9.4°). Edges are point
reflections through the end value, and the kernel is lowered to 0 at 3σ.
S is computed once over every frame of the source as a `StabilizedTrack`
and looked up at any time; `stabilize()` over a subset gives another S.

## D105. Sync: the file's exposure times, and Sync from the picture when they fail

*2026-12-01, M4.0 (m4-plan section 8).*

Frame n is at exposure stamp `E[i0 + n]` plus the camera model's offset
(−1.5 ms on the X5, D107). Sync, for edited files and cameras without
exposure times, measures the picture's rotation between frames by direct
photometric alignment of low-resolution equirects on the sphere (pure Rust),
correlates its speed with the gyro's, then fits the offset to 0.1 ms; it
refuses with fewer than 20 usable pairs or a median residual over 0.3°.
Instead of: feature matching (OpenCV) in the tree.

*Updated 2026-12-01 (amendment 1):* δ_cam is −field 28 when field 29 sets
it (−1.6 ms on Pat's files), else the model's measured −1.5 ms, as D107
says; m4-plan 8.1's "field 28 is only recorded" is corrected. Sync also
refuses with no correlation (under 0.5), an undetermined mount (Horn's
eigengap under 0.02), a bad pair or bad parameters, and the visual
estimator refuses an untextured pair or a turn past 45°. The fitted mount
is trimmed against bad pairs, and pairs across an IMU gap are left out.
Its video clock is the exposure stamps (δ then replaces δ_cam) or the pts
(the search centred on the offset guess). The Tier 2c rerun on Pat's
takes moves to M4.8, where frames can be rendered.

## D106. ambiX rotation by the picture's rotation

*2026-12-01, M4.0 (m4-plan section 9).*

First-order ambiX (ACN, SN3D); D33's directions go to ambiX's (front, left,
up) by `P = [[0,0,−1],[−1,0,0],[0,1,0]]`; the field turns by `P S Pᵀ` with W
unchanged, interpolated per sample between frames. Decoding stays M6's.

*Updated 2026-12-01 (amendment 1):* each sample is turned by its own
slerp between the two frames' S, not by a linear crossfade of their
matrices, which is not a rotation and loses up to 1 − cos(θ/2) of the field
mid-block; the slerp keeps the energy to f32 rounding and needs no block
limit. S is normalised, not asserted, and the mixer asks
`StabilizedTrack::at` at block edges.

## D107. The X5's IMU

*2026-12-01, M4.0 (m4-plan section 3; `docs/formats/insta360.md` §3.4,
"The X5's IMU against the picture").*

Gyro and accelerometer share axes (only the identity of 48 signed
permutations keeps gravity still through take 009's flips). Rig from body is
the signed permutation rig +X = body +Z, rig +Y = body −X, rig −Z = body +Y,
measured on 75 frame pairs of takes 009 and 010 against M3.6's stitched
picture (the free fit is 2.8° from it, within its bootstrap spread, and the
permutation fits as well). The gyro's scale (2000 °/s range) is right within
0.2 %. The picture's time is the gyro's at the exposure stamp − 1.5 ms (±2
ms), field 28's 1.6 ms. Field 31 matches no measured bias and stays
unverified.

*Updated 2026-12-01 (amendment 1):* through the permutation, take 008's
resting gravity in the rig is (−0.110, 0.970, 0.218), 14.1° off vertical
(looking about 12.7° down, left side about 6.4° high), not (−0.066, 0.979,
0.204) and 12°, which is the reading turned by the free fit. Take 009's
gravity spread through M4.1's reader is 8.29° at the median, not 7.3°.
δ_cam is −field 28 when field 29 sets it, else −1.5 ms
(`ImuModel::delta_cam_s`); a frame's IMU time is
`FrameClock::imu_time_s`. The bias at rest reads (−0.1335, 0.0239,
0.0569) °/s by the grouped median, matching section 3.1.

## Open

- **telemetry-parser** (Gyroflow's camera metadata parser). DJI Osmo 360
  support is only on its git master, and `deny.toml` rejects git sources.
  Options for M4: vendor the parts we need at a pinned commit with their
  license, allow that one git revision in `deny.toml`, or write our own
  parsers from `docs/formats/`. To decide at M4, after checking its license
  and what we actually need from it.

  *Updated 2026-11-01 (M3.0):* **M3: not used (D62); M4 still decides IMU
  parsing.** M3 reads the X5's trailer and DJI's calibration block with
  its own parsers, from `docs/formats/`, and does not use telemetry-parser
  even as a test oracle; DJI's field numbers come from OpenOSV's proto
  instead (`docs/design/m3-plan.md` section 20, and D62 in its section 23,
  recorded above in M3.2).
  What stays open is only whether M4 uses it to parse the IMU. Its licence
  is MIT OR Apache-2.0 and its geometry is Studio-derived
  (`docs/formats/insta360.md` §8), so the parts M4 could use are its
  parsing alone.

  *Updated 2026-12-01 (M4.0):* **M4: not used (D100).** M4 reads record 3
  with `camera::insta360::imu`. Kept open only for the cameras M4 has no
  samples of (the GoPro MAX's `gpmd`, DJI).
- **The project file format** (D47): Pat was asked on 2026-10-30
  (JSON, RON or SQLite; JSON recommended). M2 is built on JSON
  meanwhile. Another answer changes `core::project::file`, the folder's
  JSON lock and history records, the undo budget, two of `cli-json.md`'s
  codes and M3.9's schema 2 (D47's update); RON could keep the
  sidecars, and SQLite would rework the folder's write-then-rename.

  *Updated 2026-11-13 (M3.9):* still Pat's. M3.9 checked this card
  before it launched (the M3 plan's risk 15) and built schema 2 (D68) on
  JSON, the working choice; another answer reworks schema 2's file, its
  migration from schema 1 and both checked-in fixtures with the rest.
- **The interpolation default** (D50): Level, which interpolates yaw,
  pitch and roll each as an angle, or Free, which interpolates on
  SO(3) as `docs/PROMPT.md` asks. Pat was asked on 2026-10-31, with
  Level recommended; Level is the working choice, and another answer
  changes only the default `OrientMode`, not the file.
- **M3's defaults that change what Pat sees** (`docs/design/m3-plan.md`
  section 24, question 3): the lens at the centre of the default view
  (the one away from the screen, once take 15 says which), stitch
  distance 2 m, seam width 10°, proxies WhenPresent. They are the
  working defaults until Pat answers.
- **Which GoPro and DJI cameras Pat owns** (m3-plan question 4): the
  MAX or MAX 2, and the Osmo 360, for M3.18 and M3.19's clips.
- **D77's Mesa report**: drafted in D77; filing it upstream, or not, is
  Pat's call.
- **Attach socket** (A3): Pat to confirm that a local socket the GUI
  opens only when Pat turns attach on (mode 0600, Pat's user only) is
  IPC, not the network access Pat's rule forbids. Before A3 (D23).
