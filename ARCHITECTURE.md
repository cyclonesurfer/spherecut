# Spherecut architecture

This describes the design as built, plus the planned parts marked
*(planned)*. DECISIONS.md records why each choice was made.

## Crates

```
level  crate     what it holds                                 depends on
  6    cli       the `spherecut` binary                        agent app camera core export media playback render sphere
  5    app       the GUI: viewer and reframer (eframe)         audio camera core export media motion playback render sphere
  5    agent     the MCP server, its tools, the JSON contract  camera core export media motion render sphere
  4    playback  Player: decode workers, cache, slots, lock    audio core media render
  4    export    an export: decode, render, encode, checks     audio core media motion render sphere
  3    media     FFmpeg, MediaBackend, probe, MP4, doctor      camera core motion sphere
  2    render    wgpu on Vulkan, WGSL, the CPU reference       core sphere
  2    camera    cameras' raw files, read from their bytes     core sphere
  2    audio     cpal output, chunk ring, audio clock          core
  1    core      time, frames, clocks, the project model       sphere
  1    motion    stabilization maths: IMU, fusion, modes      sphere
  0    sphere    projection maths, lenses, the rig, splines    nothing

test support, used only by tests and xtask:
       boundary  Pat's truths, synth's truth as sphere's types sphere synth testkit
       synth     test patterns and media, the lens truth       camera core media sphere
       testkit   Tier 2 gates, controls, benches, samples      nothing
       xtask     check, compat, gen-media, hw-test,            synth testkit
                 fit-matrix, props, heavy
```

A crate depends only on crates at a lower level. The last column is its
dependencies among ours as `cargo metadata --offline` lists them,
dev-dependencies left out: playback and export sit side by side, and
neither depends on the other. `synth` (test patterns and media, and
backends that stand in for FFmpeg), `testkit` (test helpers),
`boundary` (since M3.5: Pat's calibration as synth's truths, and synth's
lens truth converted to sphere's types field by field, the one copy of
each that the stitching tests share; the project review's F137) and
`xtask` sit beside this stack: the crates above take synth, testkit and
boundary as dev-dependencies only, so nothing that ships links them.
motion (M4, D100) is pure maths on sphere alone: no I/O, no FFmpeg, no
GPU. It doesn't depend on camera, nor camera on it; since M4.7 and
M4.8 media joins them, once, for every surface (`media::motion`, D108:
camera's IMU and exposure records, the model's mount and the master's
frame clock, then motion's analysis and a `Stabilizer`'s `S` at any
clip time), and its Tier 2c tests take camera as a dev-dependency.

core depends on sphere (since M2.1, D48), whose projections and
quaternions the project model holds; sphere depends on no other crate
of ours. Since M3.9 the project file (schema 2, D68; schema 3 since
M3.6; schema 4 since M4.7, D110, which adds each media's `stabilize`
block) holds sphere's rig types too: a camera's media keeps its
calibration raw and parsed with its hash, its geometry with status and
evidence, its tune and its gains (`core::project::source`), so that a
render reads only the project and needs no trailer reader, and
`DualFisheye::rig` builds the `Rig` from them. media builds that source
from a file (`media::project::camera_source`, through camera's
`stitching`), never core, which reads no file; agents' `project create`
takes it now and the app's open flow in M3.10. Since M3.11 (D69) every
project renderer (the window's export, `spherecut render`, `frame
--project`, and agents' `look`, `compare`, `check` and `render`) renders
a camera's pair stitched from that source, and refuses what it won't
render by one rule in one set of words (`export::source`): an equirect
source on a camera's pair, a camera the table of cameras won't stitch,
and a camera's pair whose lenses the frame lock refuses
(`not_equirect`; `pair_refusal`, from the lenses' decoders once both
open, the window from its player's lock status), and a GoPro EAC pair
(`not_yet` until M3.18). The export itself gives each as
`cannot_export`.

camera (M3.2, D61) reads cameras' raw files from their bytes, with no
FFmpeg, and depends on core and, since M3.5, on sphere, whose
`Calibration` and `Geometry` it fills from a file's strings and its
built-in table. media depends on camera, never the reverse, so that
probe and doctor read a trailer (M3.2's unit (c) adds that edge), and
since M3.5 on sphere too, to name the binding and status of the geometry
probe reports. M3's lens maths and rig go in sphere and its blending,
seam instrument and fit in render: there is no `stitch` crate.

agent depends on export (since M2.5): the JSON contract it holds for
the CLI lists the export's codes and turns its errors and fallbacks
into `render`'s documents (D51), and A2's `render` and `job` drive the
same job handle. It depends on camera too (since M3.2): its probe
groups a recording's files by camera's naming rule (`ops::clips`,
through `insta360::companions`), and `doctor --file` reads which
generation a lens's calibration is (`doctor_file`). cli depends on
camera as well (since M3.6): `cli::fit`, the module behind the
developer tool `rig-fit`, takes a file's calibration and its camera's
table entry from it.

render depends on core and sphere only, not on media: frames reach it
through `core::video::VideoPlanes`, so the library has no FFmpeg
dependency, and its tests, the goldens and M3's stitcher make the frames
they feed it without decoding. Its test binaries do link FFmpeg, through
synth, which depends on media. audio depends on core alone: the decoded
samples reach it from playback's `audio-decode` thread.

| Crate | Role | Status |
|---|---|---|
| `spherecut-core` | Product name constants (`brand`), exact rational time and its serialized form (D27), the `--time` grammar (`TimeSpec`), what a decoded frame is (`video`: pixel layouts, planes, colour), stop tokens by generation (`cancel`), the clocks playback runs on (`clock`: the `Clock` trait, `SystemClock`, the frame-steppable `ManualClock`), the guard that a blocking call never runs on the UI thread (`blocking`: `mark_ui_thread`, `may_block`, D34), the submit gate (`gate::SubmitGate`: while the UI thread holds a swapchain image, no other thread submits to its device, D41), what a Vulkan device must have to be shared with FFmpeg's Vulkan Video (`vkplan`, which render and doctor plan it by, D25), files written whole or not at all (`fs::TempFile`, D16; since M3.9 the folder the kernel finds a file in, `fs::real_file`, and a path named as near a folder as its folders' real paths let it be, `fs::name_near`, which a project's save names its media by; since M3.16 a file opened only when it is a regular one of at most a given size, without waiting on what its path names, `fs::open_regular`), the user's folders by the XDG rule (`dirs`, since M3.16, D73: `home`, `config_home` and `data_home`, each over a pure form that takes the environment as a getter), and the project model (`project`: media, a sequence of clips with trims, view keys and markers, look-at targets, every change an `Edit` through `Project::apply`, undo `History`, the JSON project file; D47, D48; and `project::anim`, the view of a clip at a time from its keys, D50); since M3.9 schema 2 (D68), and since M3.6 schema 3, which reads schema 2's files and differs in the translation's reading alone (F021): each media's `source` (`project::source`: equirect, a camera's two fisheye lenses with their calibration, geometry, tune, gains and profile, or a camera's two EAC tracks) and its nadir and zenith `caps`, `validate`'s rules for them, and the ops `set_source`, `set_stitch` and `set_caps`; since M4.7 schema 4 (D110), which reads schemas 1 to 3 at Off: each media's `stabilize` block (`project::source::Stabilize`: the mode, smoothing, heading offset, largest correction, Lock's reference time and the sync offset, with `Stabilize::problems`, the bounds `validate` holds and its refusal of a mode other than Off off a camera's pair) and the op `set_stabilize` | M0: name and time; M1: `video`, `cancel`; slice 4: `TimeSpec`, `fs`; slice 5: `clock`, `blocking`; slice 9: `gate`, `vkplan`; M2.1: `project`; M2.2: `project::anim`; M3.9: schema 2, `fs::real_file`, `fs::name_near`; M3.16: `dirs`, `fs::open_regular`; M4.7: schema 4, `Stabilize`, `set_stabilize` |
| `spherecut-sphere` | CPU reference projection math in f64: equirect and its uv gradient, cube/EAC, fisheye lens models (`fisheye`, with M3.3's stitching models, `Unified` and `KbLens`, and the one `Canonical` distortion every reading of a camera's terms maps onto, D63), view projections and morphs and their inverse (`project_morph`), output pixels to lens coordinates (`pixel`), yaw, pitch and roll (`orient`), rotation helpers, keyed lens shapes (`LensShape`), and the keyframe splines (`spline`: the scalar spline with eases and spin, Free's SO(3) spline, `follow_spin`'s maths), grabbing the picture and zooming about the cursor for the viewer (`grab`), and a stitched lens pair (`rig`: the conventions a camera's files leave open, as data in `Geometry`, and the `Rig` built from a calibration, a geometry and a tune; M3 plan 6.2; since M3.9 serialized as the project file writes them (since M3.6 the stored translation read by a `TranslationConv`, as stored or as the camera centre −Rᵀt, schema 3's one change), with the span of a lens's slot its canvas map shows, `CanvasMap::slot_span`, that `validate` holds a principal point to) | M0; M1 slice 3a: `pixel`, `orient`, `uv_gradient`, `project_morph`; slice 7: `grab`; M2.2: `spline`, `LensShape`; M3.3: `rig` and `fisheye`'s stitching models; M3.9: the rig's types in serde, `CanvasMap::slot_span` |
| `spherecut-media` | FFmpeg in a safe RAII layer, probing with structural damage checks, our own ISO-BMFF box reader and metadata injector, a sequential video decoder, the `MediaBackend` traits with frame-exact seek in software and on VA-API or Vulkan Video with fallback to software, the render node lookup, the colour default rules, audio decoding to the output's rate and channels on the clip's time axis (`audio`, D35), a small MP4 writer and muxes of other files' streams (`encode`; since M3.5 one that carries an audio stream after the video tracks, `mux_video_streams_with_audio`, with each video track delayed by whole ticks where asked, which synth's `write_insv` muxes a camera's file with), `doctor`'s capability checks, a video track's timing tables read from its boxes (`mp4::track_timing`, and `MediaBackend::track_timing` whatever the decoder, which M3.8's lock opens on), what probe reads of a camera's own records through the camera crate (`camera`: an Insta360 file's trailer), and a project's media entry of a probed file (`project`: `project_media`'s equirect entry, since M3.9 `camera_source`, a camera file's two-lens source from its trailer, and `superseded_by_table`, whether the built-in table has since superseded a stored geometry); since M3.15 (D72) a camera's exposure record (`camera::exposure_record`, the shutter steps the exposure match restarts at) and, for the exposure analysis's Rule B alone, a catch-up that skips frames nothing refers to again after the frame it was for (`VideoRequest::rearm_skip`, `RearmSkip`), only in a stream that doesn't reorder its frames; export and playback leave it off; since M3.14 (D71) the LRV proxy's pure parts (`lrv`): the frame-count rule (`lrv_frames`: the master's rate the LRV's times 1, 2 or 4, its count the master's over that; the master's count the fewer of its two lenses', `master_frames`) and the half rule (`columns_of`, the one path from a camera's model and firmware through the camera table's `lrv_half_track` to each member's columns of the packed picture by `columns`, and `columns_for`, the same on a project's camera source), which the window reads; the frame map and its inverse and the time map (`lrv_frame_at`, the LRV frame at or before a master clip time less the LRV's lateness on the LRV's nominal grid, its frames taken at j / rate from 0), which the Tier 2 rows and the properties read, while the window's player shows that frame by an exact seek; and a request's place in a lock group (`VideoRequest.place`, which only a test backend reads); since M4.7 and M4.8 the one join of a camera's IMU and its frames (`motion`, D108: `read` and `cached` give a file's `MediaMotion` on the master's frame clock, `stabilizer_for` and `stabilizer` a `Stabilizer`, `S` at any clip time, for a media's block, and `imu_present` answers from the trailer's index alone); since M4.9 probe's `CameraFile.imu` (samples, rate, form, whether the model is measured) from the trailer's index and camera's `imu_ends`, never the IMU record's payload | M0; `MediaBackend` from M1 slice 2a, hardware from 2b, audio from 6; M3.0: `track_timing`; M3.2: `camera`; M3.5: the mux's audio stream; M3.9: `camera_source`, `trailer_source`, `superseded_by_table`; M3.15: `exposure_record`, `RearmSkip`; M3.14: `lrv`, `VideoRequest.place`; M4.8 (unit 8A): `motion`; M4.9: probe's `imu` |
| `spherecut-synth` | Synthetic scenes (grid, high-frequency, seam), YUV conversion at any matrix, range and subsampling, the supersampled ideal of a view (`render_view_ideal`, which the goldens hold minified views to), tones and first-order ambiX, test clips (open GOPs, edit lists, VFR, Matroska remuxes, seeded noise for camera bitrates) and broken files, `SyntheticBackend` and `GatedBackend`; for M3's camera files, the lens truth synth plants (`lens`: one calibration's stored numbers, `CalibTruth`, and `Planted`, synth's own enums for the conventions a camera's files leave open), the frame codes in a lens image's corners (`code`) and the two-track pair clips with their coding read back (`media::write_pair`, `track_coding`), and the Insta360-like trailer writer (`insv`: the X5's records for a master and its LRV, `Records::x5_like` and `x5_lrv`, laid out by `inst_box` and appended by `append_trailer`, with the trailer faults of `InsvFault` planted on request; and since M3.5 a whole master and its LRV, `write_insv`: each lens coded alone, losslessly or as a camera codes, then muxed with a silent AAC stream through media's mux, the trailer appended, and the MP4's own faults planted in the tracks) and the calibration-string printer (`insv::print`, at the X5's precision), which share no code with camera's reader and parser (M3 plan 4.1 rule 2); and rung 1's camera, far tune, frames and views (`rung`), the one copy that render's `tests/instrument.rs`, rung 3 and M3.7's rung 2 all take, with the rig they are stitched with left to spherecut-boundary's `sphere_rig`; and since M3.9 the export and viewer fixture (`project`, M3 plan 11.5): rung 3's file made a project as the app makes one of a camera file, then one `set_source` of the geometry rung 3 planted (`PLANTED_GEOMETRY`, `planted_geometry`) and one `set_stitch` of a tune a render can show (`fixture_tune`), with Fixed gains or, in its twin, an Auto track, handed out with their numbers apart from the projects (`stitch_fixture`, `StitchFixture`) | M0; M1 slices 2a, 2b and 3b; M3.0: `lens`; M3.1: `code`, the pair clips; M3.2: `insv`; M3.5: `insv::write_insv`, `rung`; M3.9: `project`; M4.8: the IMU follows the rig; M4.9: `InsvSpec.audio`, an ambiX track (four-channel AAC from `audio::ambix_source`, `SA3D` put back after the mux) |
| `spherecut-testkit` | Tier 2 gating (`tier2::require_*`, the `TIER2-SKIP:` marker): Tier 2h's gates, `require_audio_device` among them, which call `require_hw_run` first and so skip unless hw-test set `SPHERECUT_TIER2`, and Tier 2c's `require_samples_cpu`, which needs only `SPHERECUT_SAMPLES` (M3 plan 4.4, D60); the control every check runs beside it, which must fail (`control::must_fail`, D32, D60); Pat's takes by role (`samples::role`, from `samples-roles.toml`); how far a test's code raises the process's peak resident set (`memory::peak_rss_growth_kib`, M3 plan 4.3's K3), and since M3.11 the machine's memory as a run found it (`memory::read` into a `MemoryRecord`: `MemAvailable`, `Cached`, `compact_stall`, `thp_fault_fallback` and THP's `enabled` and `defrag`, with `MemoryDeltas` for the change over a run; F094), which hw-test's "## Memory" section and the playback and export benches' notes write; benchmark recording (`bench`, with latency percentiles, into the file hw-test names in `SPHERECUT_BENCH_OUT`, else to stderr), FNV-1a hashing (`fnv64`), and Pat's four calibration strings as text in one place (`pats`, with `pats::tokens`; the project review's F137), which `spherecut-boundary` parses; the copies left in synth's `src/lens.rs` and sphere's `tests/rig.rs` and `tests/unified.rs` are held to them by drift tests of their own (M3.5's units (a) and (b)), camera's and cli's tests keep none (camera's read each lens number they name from `pats` at its token; what they and cli's still write out, the X5's canvas, lens type, packed words and field 27's window, and two samples whose value nothing depends on, `pats` lists with the files that hold each), and camera's Tier 2c test holds the files to them | M0; M1 slice 3a: `fnv64` (and `compare` until M2.4); M3.0: `control`, `samples`, `require_samples_cpu`; M3.1: `memory`; M3.5: `pats`; M3.11: `memory::read`, `MemoryRecord` |
| `spherecut-boundary` | Test code only, and only ever a dev-dependency (the project review's F137): Pat's X5 calibration as synth's truths (`pats`, parsed from `testkit::pats` by the format notes' token layout with its own code, never camera's parser), and the boundary where synth's lens truth meets sphere's lens maths, field by field (`calibration`, `geometry`, `quarter_turn`, `euler_conv`, `v6_reading`, `lens_model`, and `sphere_rig`, `Rig::build` through them). synth's library shares no code with sphere (M3 plan 4.1 rule 2); this crate depends on both, and synth's `lens_against_sphere`, render's stitching tests, rung 3 and camera's tests share it instead of keeping copies | M3.5 |
| `spherecut-camera` | Cameras' raw files, read from their bytes with no FFmpeg (D61, and the M3 plan's D62): the Insta360 trailer and its records (`insta360::read_trailer`, `read_record`, under the limits in `insta360::limits`), the metadata record (`parse_metadata`, through the schema-less protobuf walker `pb::Walker`), the thumbnail, IMU span and exposure records, the calibration strings parsed into named tokens and printed back byte for byte (`insta360::calib`), and a recording's files, by name (`companions`) and by bytes (`verify_companion`). Every trailer reader (`read_trailer`, `read_record`, `verify_companion`) takes `impl Read + Seek` and calls `may_block` first. Since M3.5, the conversion to sphere's rig: the V3 and V6 strings and field 27's window as `sphere::rig::Calibration` (`insta360::to_calibration`, which refuses numbers a rig can't hold with `CameraError::NotCalibration`), the built-in geometry table (`insta360::known::lookup`: for a model and firmware, the conventions its files leave open as `sphere::rig::Geometry` with a status and evidence, and the LRV's half order and the screen side; the X5's row is what M3.6's fit on clips 8 and 10 left, as `rig-fit --known-row` printed it, provisional until takes 14 and 15 (`docs/research/m3/fit-clip8.md`), and a firmware or a model the table doesn't list gets it as provisional, saying so), and `insta360::stitching`, both for a file's metadata with the generation field 136 names, the one entry probe and the stitch read. Since M3.16 (D73), the stitch profile store (`profile`): a camera's tunes kept as `<name>.json` files in `<config home>/spherecut/stitch/<make>-<model>-<serial>/`, the one module of camera that opens files by path: its own in a camera's folder one name below a root its caller gives (inside the root by name only: a camera's folder that is a symbolic link is followed), and through `load` a path its caller gives (`list`, in the names' order with names that begin with a dot left out, `load` through `core::fs::open_regular`, `save` through `TempFile`, which replaces a profile or mark that is a symbolic link rather than writing through it, the `default` mark's `mark_default` and `default_of`, each calling `may_block` first; and `read`, which takes an `impl Read` its caller opened), the file's format and its limits, and the edits that apply a profile to a camera's media (`edits`: one `set_stitch`, or one `set_source` for a profile with a geometry, with the profile named as provenance). Since M4.9 `insta360::imu_ends`, the IMU record's sample count from the index's size and its first and last stamps from two 20-byte reads, for probe. Later, other cameras | M3.2: the types, then its units (a) to (d); M3.5: `to_calibration`, `known`, `stitching`; M3.16: `profile`; M4.9: `imu_ends` |
| `spherecut-motion` | Stabilization maths in f64 on glam, with no I/O, FFmpeg or GPU (D100): IMU samples checked once (`imu`), the mount (`mount`), the gyro's integration, its bias from still spans, gravity fusion with the bias refitted without one (`fuse`), the heading (`heading`), the modes Off, Lock, Follow and Free and their smoothing (`stabilize`: `S` per frame, or a `StabilizedTrack` over the whole source looked up at any time), a synthetic IMU for tests (`synth`), the picture's own rotation and the IMU-to-video offset (`visual`, `sync`); and the one entry point, a clip's motion analysed once from its samples and mount (`clip::ClipMotion`). camera's `FrameClock::imu_time_s` and `ImuModel::of` give it a file's frame times and mount | M4.1 to M4.6 |
| `spherecut-render` | The wgpu device (Vulkan only), canonical plane textures with area mip chains, the upload path, the projection and encode shaders with colour from `ColorInfo`, headless stills and readback, and the f64 CPU reference the tests hold the GPU to (D31), with the golden images in its tests (D32); for export, equirect output, the output frame, the YUV pass for the encoders, motion blur and a frame's views from the clip's keys (`output`, D49); image comparison (`compare`: PSNR, SSIM, per-pixel difference statistics, and since M3.4 their weighted forms), from testkit so that agent can use it (amendment 2 item 32); for stitching (D65), the CPU reference's stitch of a lens pair (`reference::render_rig`, with debug modes 4 to 7, and `render_rig_of` on a `LensPair` made ready once) and the seam instrument (`seam`: the masks, the strips about the seam, a bin's shifts and the signature with each term's standard error), held to synth's lens pictures by rung 1 and the attribution matrix (`tests/instrument.rs`); since M3.7 the shader's stitch (D66): `shaders/rig.wgsl`'s `fs_rig` and `fs_rig_strip` beside `fs_project`, the rig's uniform (`rig::pack`), a pair through `StillRenderer` (`SourceFrames`, each lens from its own `PlaneSource`) and its strips, and a rig's LOD map (`reference::rig_lod_map`), held to the CPU reference by `tests/rig_shader.rs`, rung 2 and the `dfish_*` goldens; since M3.6 the fit (`seam::fit`, M3 plan 8.4 to 8.6: a clip's frames at rest fitted through stages G, F and J into a `FitReport`; beside it the up-and-down rule, the camera's thumbnail registered against our stitch, take 15's lumas and the image circle's centre, fitted to the arcs in a frame's corners (`fit::outside`), and whether one lens runs late, from the pixels (`fit::offset`, 4.3); and 8.6's rules as one function, which makes a table `Entry` of one or two reports, and the flag on a canvas map under which the sectors' depths can't be a scene's (`fit::verdict`, `suspect_scale`)) and the field a candidate geometry predicts across the seam for a scene at a stated depth, which the fit steps on between unwraps (`seam::predict`); since M3.13 (D70, D65) the seam's reading (`seam::reading`: the strips' tier for a rig from the source's scale, `tier_for`, and `read`, a bin's shifts read into the seam's number, its terms, its dominant term and the hint that undoes it, the one function the tests, the window's Measure seam and agents' `look` call), the distance a clip's frames show at one time (`seam::fit::distance::sector_q`, the median of the sectors' q), and the strips drawn from a viewer's shown slots, on a target of their own, and read back (`still::SlotStrips`); since M3.15 (D72) the exposure match's estimator (`seam::gain`: a frame's ratio of block 1's level over block 0's in the overlap, at the stitch's own rays at unit gain, split between the two lenses by `Gains::at`, the clip's zero-phase track with its restarts at record 4's exposure steps and its bound at ln 16, and rung 1's step across the seam, `seam_step`); since M3.14 (D71) a frame's columns as a frame of their own (`upload::Columns`, the packed LRV's half), path B's planes of it (`Columns::buffer_planes`) and `upload_from_buffer`'s end check at wgpu's rule for a buffer-to-texture copy; since M4.8 a view turned by a stabilisation `S` (`ViewParams::turned` and `FrameViews::turned`: the orientation `S⁻¹ · q`, through the uniform's `rot` with the WGSL unchanged, D109), held on the GPU by `tests/stabilize.rs`'s round-trip rung; later scopes | M1 slices 3a and 3b; M2.3; M2.4: `compare`; M3.4: `seam`, `render_rig`; M3.7: `rig`, `fs_rig`; M3.6: `seam::fit`, `seam::predict`; M3.13: `seam::reading`, `seam::fit::distance`, `still::SlotStrips`; M3.15: `seam::gain`; M3.14: `upload::Columns`; M4.8 (unit 8B): `turned` |
| `spherecut-playback` | The headless playback engine (D34), with no UI type: the `Player` the GUI's viewer and the playback benchmarks drive (commands that never wait, `present` once a UI frame, `snapshot`, `events`, shutdown), which the export doesn't: it runs threads of its own (D52); a decode worker per video stream, on a decoder chosen from doctor's checks (`decoder`), with seeks answered from the cache's runs and catch-up; the bounded frame cache (`FrameCache`: decoded frames linked by run, the window ahead of the playhead, eviction and back-pressure) and its budget (`budget`: from `/proc/meminfo` and cgroup v2 limits, or a size given); the GPU slots (`SlotRing`) the upload thread fills and the presenter shows from; the file's audio (`audio`: `DeviceAudio`, which opens the output and the `audio-decode` thread, and the preroll that waits for audio, D35); and the numbers the overlay, the smoke run and the benchmarks read (`PerfStats`); and the frame lock (`lock`, D67): a camera's two lenses, opened with `Player::open_locked`, shown only as pairs of frames at one clip time; since M3.14 (D71) a group of two members over one stream (`LockSpec.columns`, each member's columns of the LRV's packed picture), whose frames the upload pass puts in the slot of each member's place, whatever the group's status, a member with columns downloaded under VA-API's opt-in import | M1 slices 5 and 6; M3.8: `lock`; M3.14: `LockSpec.columns` |
| `spherecut-audio` | The audio output (D35): the default device through cpal (PulseAudio's protocol, else ALSA) on the `audio-out` thread, the null output where there is none, the fake device the A/V tests script; the lock-free chunk ring the decoder fills; the callback all three run; and `AudioClock`, the clock video follows. Later mixing, ambisonics and loudness | M1 slice 6; M6 |
| `spherecut-export` | The export (D52): `Export` runs an `ExportJob`, a project's sequence, on three threads (decode, render through the YUV pass, encode and mux) into a locked temporary file, then one last pass (V2, `SA3D`, the V1 box, the moov first) and section 9's read-back checks before it is put in place; the presets and their bitrates, the software encoders (libx264, libx265, libsvtav1) under a VBV cap, the size estimate and free-space check, audio copied (AAC and PCM cut to the sample), AAC or none; the job handle (progress, cancel, wait, the `Report` with each stage's time) that cli, the app and A2 drive; the VA-API encoders (VBR under the same cap, Mesa's quality level) tried before software, with a restart in software when one fails in its first second, and the decode on VA-API going on in software; since M3.11 (D69) a camera's pair: its two lenses decoded on K1's path (Vulkan Video or VA-API download, as doctor's decode checks say, going on in software) on the one decode thread, zipped by clip time (`lenses_apart` when a pair's times differ), rendered through the project's rig and gains, and ended at the shorter lens (`lens_short`), with F052's colour check on every export and the refusals every project renderer shares (`source`); the pace an export from the app keeps while the UI is busy (`Pace`, one frame per UI pass, standing aside while the viewer plays; a locked pair's lead counted in pairs); since M3.15 (D72) the exposure analysis (`analysis`), the driver of a clip's exposure match on the export's decode path (its pair arm, `pair_decode_mode`): both lenses read in lockstep at the 4 Hz instants (frame by frame at 30 fps or less, and above it catching up past frames nothing refers to, the skip asked for again after each target in a stream that doesn't reorder: `RearmSkip`), or at the keyframes alone, from the master or its verified LRV, each pair's strips taken on the caller's GPU or the CPU and its ratio kept, standing aside on a `Pace` while the viewer plays and ending on its cancel flag, one body for the window's job and the agent's; since M4.8 a media's stabilisation (D109): `stabilize::applied` gives the media's `Stabilizer`, or none with the `not_stabilized` words (among them no IMU, a camera never measured, frames outside the IMU's span, an IMU that can't be read or couldn't be analysed), for the export, `frame --project`, `render` and agents' renderers alike, and the export turns each frame's views once by `S` at the shown source frame's clip time (the held pair's under `late`), so an Off export is M3's byte for byte; it depends on motion for `visual` (D108), the one home of the visual rotations Sync fits the IMU to (`visual_pairs`: frames at `S = I` on render's CPU reference, `rotation_between` on consecutive ones, times on the file's clock before the block's offset), which the app, agents and the CLI all reach; since M4.9 it depends on audio, whose `ambix::rotate_block` turns a 360 export's ambiX field with the picture (D111): `audio::turns` (an equirect output turned by its orientation, or a stabilised media) makes `run`, `needed_bytes` and `planned` encode a turning ambiX copy again, and a `Turn` (`R = O⁻¹ · S`) beside the plan turns each decoded block; through audio, export and so agent link cpal and ALSA | M2.4; M2.5: VA-API, the order and fallback, the decode path, stage times; M2.7: `Pace`; M3.11: the pair, `source`; M3.15: `analysis`; M4.7: `visual`'s signature; M4.8: `stabilize`, the turned views, `visual_pairs`; M4.9: ambiX turned |
| `spherecut-app` | The GUI (D33, D36): eframe on render's device; the tiles (the viewer beside two rows of tabs: Info, Inspector, Doctor and Files, then Curves, Sphere and, since M3.10, Stitch); the viewer's paint callback, one pixel per pixel, which since M3.10 (D70) paints a camera's locked pair stitched through the project's rig (its `DrawKey` the two lenses' slots and frames by track, the view, the filter, the debug mode and the rig's revision; `Doc.rig`, built again by `Doc::sync_rig` only when the source, the tune in use or the lenses' sides change); the drag, zoom and projection switch (`view`); transport and scrubbing; the doctor check on a worker and its banners; the player's notices (`notices`); the overlay (`overlay`), the settings and their window (`settings`), the raw view, the smoke run (`smoke`) and the toolkit check's timeline prototype (`proto`, D53); `run`, which the CLI calls with no command; the reframer (M2.6, D54): the open project and its undo history (`doc`), the file work as jobs (each project file opened under its lock with the history beside it, and never saved over a file changed on disk: A2.3, D57), the keyed view and look-around and the output frame (`reframe`), and the timeline strip (`timeline`); and (M2.7, D55) the curve editor (`curves`), the sphere overview (`overview`), the Inspector and look-at targets (`inspector`) and the export window with its job (`export`); and since M3.10 (D70) the camera half of the open flow and the window's `set_source` edits ("Stitch it", "Treat as equirect", Swap lenses, the table's geometry: `source`), the Stitch pane (`stitch`: the geometry's status and evidence read-only, its conventions as switches behind Advanced, each lens's numbers, the seam's width, distance and view), the stitched overview with its band and the lenses' axes, the lock's notices, and the tests' switches (`AppState.controls`, which the app never sets); since M3.11 (D69) the window's export of a camera's pair, stitched through the project's source with doctor's decode checks passed to it, refused in `export::source`'s words, its lead counted in pairs while the viewer plays; since M3.13 (D70) the seam's fine tune (`fine_tune`): the Alt-drag near the seam that turns lens B and Shift+Alt's vertical drag that sets the distance, each one undo step, Measure seam on the viewer's shown slots, and Estimate distance on a worker with a `Pace` of its own (`AppState.estimate_pace`, D56); since M3.16 (D73) the Stitch pane's Profile line (`profile`): Apply…, Save profile as… and Use for this camera, each stitch profile read or write off the UI thread: list, save and mark on a profile job (`Reframe::profile_pending`, the tests' slow directory `Controls.profile_hold`), a new project's default on the job that makes it; the root `$XDG_CONFIG_HOME/spherecut/stitch` or `~/.config/spherecut/stitch` (none under `--smoke`), set with the export device and the smoke driver by `run::configure`, which the smoke tests' app goes through too; and a new project of a camera's file opened with its serial's default stitch profile as its clean first step, under a notice whose Undo takes it back while that step is the top one; since M3.15 (D72) the Stitch pane's Exposure line (`exposure`): Off, Fixed with Match now, and Auto, whose analysis runs on a job on a pace of its own (`AppState.exposure_pace`, D56) and is recorded as one undo step, "Exposure match", with a stale track's Analyse and the rerun an edit arms after a quiet second; and a new camera project's analysis started as it opens (`AppState.exposure_on_open`, set by `run::configure` outside `--smoke`), its step after the profile default's; since M3.14 (D71, D80) the LRV proxy (`proxy`): the lookup on the Info pane's probe job, which finds a camera file's LRV and has its record 4 verified, the switch to the LRV once the master pair has opened, its lenses have locked and the making has read its infos, which can be before the project exists, the project being made on the master's info either way, and never for a master whose lenses don't lock, which stays shown as its lenses with the lock's notice (each member's columns by media's half rule through one path, `media::lrv::columns_of`, on the probe's camera and the tracks the pair opened in, before the project and after), the proxies setting (`Settings.proxies`) and View ▸ "Proxies (LRV)", which reopen the player at the same time, every frame number, mark and step on the master's grid, the fallback notice's offer of the LRV, and an LRV opened alone, shown flat with "Open the master"; since M4.9 the Stabilize pane and the viewer's stabilisation (`stabilize`, after Stitch in the lower tabs; D109, m4-plan amendment 4): `AppState.stab` and `stab_tick`, one job at a time making the open media's `Stabilizer` (`media::motion::stabilizer_for`) while the last one is shown, the stitched draw and the overview turned by `S` at the presented pair's time, `AppState::rig_view` for a rig-space pick, the pane's mode, Smoothing, Heading offset, Max correction, Lock here and their previews (`Doc.stabilize_preview`), the telemetry strip, and Sync, a job of its own through `export::visual::visual_pairs` that stands aside while the viewer plays and ends in one edit (it depends on motion for `motion::sync`); the smoke run's `--smoke-stabilize`. `SpherecutApp::ui` takes an egui `Ui` and no eframe type, so kittest drives what eframe runs | M1 slices 7 and 8, M2.6, M2.7; M3.10: the stitched viewer and overview, `source`, `stitch`; M3.11: the pair's export; M3.13: `fine_tune`; M3.16: `profile`; M3.15: `exposure`; M3.14: `proxy`; M4.9: `stabilize` |
| `spherecut-agent` | Agent integration (D23, D43 to D46, D57 to D59): the MCP server (`rpc`) and its eleven tools with their hand-written schemas and the validator for them (`tools`, `schema`, `ops`): probe, look, analyze, check and doctor (A1), then project, edit, undo, render, job and compare (A2), of which `spherecut call` runs all but render and job (`CALL_REFUSES`) and refuses an Auto `set_stitch`; the roots (`roots`), every limit an agent is held to (`limits`), a tool's failure with its code (`error`) and text from media files made safe to hand on (`text`); the JSON contract of `--json` (`contract`, D27); frame's core that look renders through (`still`), and since M3.5 a camera's pair opened, sought and stitched (`Still::open_pair`, `StillPair`, by `pair_stitching`'s calibration and geometry): on the GPU since M3.7, each lens decoded as `Still::open` decodes one stream (two copy-outs under path B, two imports under zero copy, the bytes otherwise) and drawn through `StillRenderer`'s pair, or on the CPU reference with no GPU, which `frame` and, since M3.7, `look` stitch through (`look` decodes by the copy path alone: it has no zero copy), look's canvas and font (`image`, `font`), the instructions and the skill; A2's project ops (`ops::project`, `ops::edit`, `reference`), render jobs (`jobs`, `ops::render`, `ops::job`), and a project's frames for compare, look and check (`ops::sequence`, `ops::compare`); since M3.2, what `doctor --file` says of a camera's file (`doctor_file`) and a recording's files grouped by camera's naming rule (`ops::clips`); since M3.9, schema 2's sources: `project create` and `edit`'s `add_media` make a camera's file a `dual_fisheye` source (media's `camera_source`), `set_source`'s camera form takes the calibration from the file (`calibration_mismatch` when a source sent whole isn't the file's), `set_stitch` and `set_caps`, the summary's `source`, `warnings` on every tool's result (F049), media named by id in errors (F051); since M3.11 a project's pair rendered stitched by its own source in look, compare, check and render (`Still::open_project_pair`, its gains read at each pair's clip time), with the export's refusals (`ops::sequence::refuse`: `not_equirect`, and `not_yet` for an EAC pair until M3.18), and a render's output named by the folder the kernel opened (F053); since M3.13 look's mode seam (each lens alone and their difference at the seam's places, with the seam's reading from the CPU strips, `StillPair::reading`) and the skill's fifth recipe, fine-tuning a camera's stitch; since M3.16 (D73) `edit`'s `apply_profile`, the server's own op (`reference::SERVER_OPS`): a stitch profile opened by its path beneath the roots and recorded as the one edit it stands for, with the `bad_profile` code and the `other_calibration` warning; since M3.15 (D72) the exposure match, a second kind of job (`ops::exposure`): `edit`'s `set_stitch` with `gains` `{"mode": "auto"}` alone saves its step and starts it, `job` follows it to one more step, "Exposure match", or to the new code `stale_basis`, and the summary marks a stale Auto track; since M4.7 and M4.8 `set_stabilize` and a project's renders turned by `S`; since M4.9 `analyze`'s `telemetry` (`ops::analyze::telemetry`, D112: the IMU in buckets and events at look's clip times, from one `media::motion::read`; it depends on motion for `BiasSource` and `DOUBT_RATE`) and probe's `imu`; later the GUI attach bridge | A1, A2; M3.2: `doctor_file`; M3.5: `Still::open_pair`; M3.9: the camera form, `calibration_mismatch`, `warnings` on every result, `not_yet`; M3.7: the pair on the GPU; M3.13: look's mode seam, the fifth recipe, `look` at a camera's file; M3.11: a project's pair stitched; M3.16: `apply_profile`; M3.15: the exposure match's job, `stale_basis`; M4.9: `telemetry` |
| `spherecut-cli` | The `spherecut` binary: the GUI with no command (slice 7), `probe`, `doctor`, `frame` (and `frame --project`, a sequence's frame as the export renders it; since M3.5 `--projection equirect`, and a camera's pair stitched with `--geometry` (since M3.6 a whole geometry from a file too, `file=`), `--stitch-distance` and `--seam`, on the GPU since M3.7 or on the CPU under `--reference`, or one lens raw with `--lens`), `render` (a project's export, one envelope a line, D51; since M3.11 a project of a camera's pair exports stitched and `frame --project` renders it so, both refusing what the export refuses: `not_equirect`, and `not_yet` for an EAC pair until M3.18), `mcp`, `call` and `agents install-skill` (A1). Its library half re-exports `spherecut_agent::contract` as `contract`, and since M3.6 holds `rig-fit` (`fit`, M3 plan 8.9), the developer tool that fits a camera's geometry to its clips: the named frames decoded in software a pair at a time, the calibration and the table's geometry through camera's `stitching` (cli depends on camera for them, for record 2's thumbnail and for the table's row, D28), render's fit and 8.6's rules, and the report as JSON with the row the table would hold. The `fit` feature gates the `rig-fit` binary alone: the module is always built, so that its tests run in `cargo xtask check` | M0: `probe`, `doctor`; M1: the JSON contract; slice 4: `frame`; slice 7: the GUI; A1: `mcp`, `call`, `agents install-skill`; M2.5: `render`, `frame --project`; M3.5: frame on a camera's pair; M3.9: `not_yet` and `provisional_geometry` in `render` and `frame --project`; M3.11: a project's pair in `render` and `frame --project`; M3.7: frame's pair on the GPU; M3.6: `fit` and the `rig-fit` binary, `--geometry file=` |
| `xtask` | `check` (since M3.11's fix round without the heavy set, Tier 1 tests too slow for every check, which `check --merge` runs after the rest and `heavy` alone: D60; since D84 its Tier 1 run held to the everyday total, its test binaries' times summed against `cost::TOTAL_S`, with every Tier 1 test of 10 s or more in the heavy set), `compat` (clippy and a link of the tests against other FFmpeg builds, and Tier 1 against one, D2), `gen-media`, `hw-test`; since M3.6 `fit-matrix` (the fit's planted-truth matrix, M3 plan 8.5: one run of render's `fit_matrix` test, in release or with `--dev` in the dev profile, which sets `SPHERECUT_FIT_MATRIX_OUT`, the file the test writes its report to and skips without, to the caller's own value or to `fit-matrix/report.json` in cargo's target directory, passes `--only` on unread as `SPHERECUT_FIT_MATRIX_ONLY` and without the flag takes that variable out of the run, so the caller's shell can't narrow it, prints the report with its path, and fails when the test fails, is skipped or doesn't run, or writes no report, and then runs the heavy set's fit lines) and `props` (the property tests of the crates a diff touches, a moved file touching both its crates, and of every crate whose tests link one, by `cargo metadata`, each property target alone at `PROPTEST_CASES=100000`; the project review's F060). Both read cargo's and libtest's output as `hw-test` does | M0; `compat` from 2026-10-24; M3.6: `fit-matrix`, `props`; M3.11's fix round: `check --merge`, `heavy`; D84: `cost` |

Crates are created when they get real content, not as empty shells. The
planned ones above don't exist yet. Every crate root forbids `unsafe`
code except media's and the `spherecut` binary's, which deny it and allow
it only in named FFI modules (media's `ffi` and `hwprobe`; the binary's
`interrupt`, the SIGINT handler that frame, render and call install,
from slice 4, and its `exit`, whose `_exit` ends `spherecut mcp` when a
call is stuck, from A1.1, D44), and render's, which allows it in
`dmabuf` and `vkshare` alone (slice 5b's zero copy, DECISIONS D28).

## Media crate (as built in M0, with M1's confinement of FFmpeg and `MediaBackend`)

`unsafe` code lives in two modules, each block with a SAFETY comment:

* `ffi.rs` holds what ffmpeg-next doesn't cover safely: codec-parameter
  fields (colour, channel layout, display matrix, profile, extradata),
  stream media types, hardware device types and codec hardware configs,
  `HwDevice` (a reference-counted device context, released on drop) and
  `HwError`, the `get_format` callback that refuses software fallback,
  opening files with FFmpeg confined to them, reading metadata, finding a
  stream's decoder, opening decoders under a picture size limit and a video
  decoder by its int codec id, reading a frame's format, planes,
  timestamps, flags and colour codes as ints (`frame_fields`), the
  layout a pixel format is uploaded in (`pixel_layout`, from
  `AVPixFmtDescriptor`) and the format swscale converts the others to
  (`conversion_target`, `Scaler`), copying hardware frames to system
  memory (`download_into_pool`, into a `DownloadPool` of buffers mapped on
  huge pages for Vulkan and from `av_buffer_alloc` for VA-API, and
  doctor's `download_frame`) and the surfaces a hardware decoder keeps spare
  (`set_extra_hw_frames`), `av_seek_frame` and the demuxer index (its end, its first,
  last and shown entries, its timestamps, the keyframe before a time),
  skipping non-reference frames, the bytes a frame's buffers take
  (`buffer_bytes`), setting other streams to `AVDISCARD_ALL`, an audio
  decoder opened by its int codec id with its sample format and channel
  layout read as ints (`open_audio_decoder`, `audio_frame_fields`), the
  RAII `Resampler` (`swr_alloc_set_opts2`, `swr_init`, `swr_convert`)
  to packed f32 (D35), library versions, and the
  bridge that sends FFmpeg's `av_log` to `tracing` under the target
  `ffmpeg`. Its child `ffi::vulkan` (slice 5b's path B) makes FFmpeg's
  Vulkan device context on the renderer's own device from its raw
  handles and queues (`HwDevice::vulkan_shared`), and gives a Vulkan
  Video frame's images and their state under FFmpeg's frame lock
  (`VkFrame`, core's `VkPicture`). C enums are never made into bindgen's
  Rust enums (DECISIONS D11). In more detail:
  * The log bridge sends one event per line, each with the `[hevc @
    0x...]` prefix of its context. A line FFmpeg logs in several calls
    waits in a thread-local buffer until a call ends it, and a call that
    holds several lines gives each of them its prefix (D12).
    `end_log_line` sends a line that never got its end.
  * The `get_format` callback keeps its bookkeeping in the codec context's
    `opaque`: the device's pixel format, and flags that describe the
    latest call. Asked: FFmpeg has called it at all. Taken: the latest
    call offered the device's format and it was taken. Decoded: a frame
    has come out on the device since. Withdrawn: the latest call lacked
    the format right after a call that took it, with no device frame in
    between. `hw_refusal` reads them as a `HwRefusal` (D14).
  * Given a device, `open_video_decoder` takes the first decoder for the
    codec whose hardware configs offer `hw_device_ctx` for the device's
    type, not FFmpeg's default decoder: for AV1 that is libdav1d, which
    only decodes in software.
  * A slice from `plane` ends inside the `AVBufferRef` that holds the
    plane, so a frame the decoder cropped on the left can't make it run
    past its buffer.
  * `open_input` opens every file Spherecut demuxes, and holds FFmpeg to
    that file (D24). It refuses a path that isn't a regular file, and
    gives FFmpeg `file:` followed by the path's raw bytes, so a name like
    `concat:x.mp4` is never read as a URL (and a path that isn't UTF-8
    works, where ffmpeg-next's `format::input` panics). It identifies the
    demuxer first (`av_probe_input_buffer2` under the file protocol) and
    refuses any outside `DEMUXERS`, the MOV/MP4 family and
    Matroska/WebM, by name (`OpenError::Container`), before that demuxer
    runs. It then opens the file with that demuxer, `protocol_whitelist`
    `file`, a `format_whitelist` of `DEMUXERS`, MOV's `enable_drefs` 0
    and its own `io_open`, `open_only_the_file`, which lets FFmpeg's
    `io_open` open only the context's own input and refuses every other
    open with EPERM. A thread-local list (`RefusalWatch`) names what was
    refused during the open (`OpenError::Nested`). The decoders
    `avformat_find_stream_info` opens get `MAX_PIXELS` through its
    per-stream options. When one of them refuses a stream's size and
    FFmpeg leaves the stream at 0x0, `open_input` puts back the size the
    demuxer read from the container, so that callers can name it.
  * `open_decoder` opens every decoder (`probe`, `VideoDecoder`,
    `open_video_decoder`, doctor's probes) with `max_pixels` =
    `MAX_PIXELS`, 2^27 pixels (16384 × 8192), and with
    `AV_CODEC_FLAG_UNALIGNED`, so a frame is cropped exactly as its
    stream says, not by as much as keeps its planes aligned (D30).
    `TooLarge::of` says whether a stream's size is over it, with the
    width padded to 64 as FFmpeg pads rows before it checks; `probe`
    warns of such a stream and `VideoDecoder` refuses it
    (`MediaError::PictureTooLarge`), by its size, before any decoder
    fails on it. `clippy.toml` forbids
    ffmpeg-next's own input, output and decoder opens (`format::open`,
    `format::input*`, `format::output*`, `Decoder::open*` and the like),
    and `std::net`'s TCP and UDP types, elsewhere.
  * `dict_entries` reads metadata as lossy UTF-8 (U+FFFD for bytes that
    aren't), because ffmpeg-next makes `&str`s of it unchecked.
  * `download_into_pool` copies a device frame into a buffer of an
    `AVBufferPool` built for the frames context's `sw_format` and the
    frame's size: every plane in one buffer, rows 256 bytes apart and
    planes on 256-byte boundaries, so render's staging belt copies a
    plane in one go (`write_texture` does where the row is a multiple of
    256 already, or the device's `optimalBufferCopyRowPitchAlignment` is
    256, and otherwise copies row by row; D31). The buffer returns to
    the pool when the frame's last reference drops, and a new format or
    size rebuilds the pool.
    The pool's allocator counts the buffers it makes, which
    `DecodeStats::download_buffers` gives.
    The left and top crop FFmpeg leaves on device frames is applied after
    the copy, exactly, as software decoding applies it (`as_downloaded`
    gives the fields the frame will have). It serves VA-API and Vulkan
    alike (D30).
  * The VA-API drain (D79): `va_sync_surface` looks `vaSyncSurface` up
    once in the libva the process has already loaded (`dlopen` with
    `RTLD_NOLOAD`, then the global scope), so it never loads a library,
    and gives `None` where there is none. `vaapi_surface` reads a
    VA-API frame's surface (`data[3]`) and its frames context's display
    (ffmpeg-sys-next's `AVVAAPIDeviceContext`). A `SurfaceSet` keeps, in
    order, each surface a decoder has handed out a frame of, at most 64
    (forgetting the oldest past that, counted as overflow), and holds
    the frames context while it keeps any; a surface of another frames
    context replaces them all. `drain` calls a sync on each surface
    once, in order, and counts those it waited 0.5 ms or more for and
    those that failed, forgetting a surface whose sync failed;
    `drain_vaapi` runs it with libva's `vaSyncSurface`.
* `hwprobe.rs` (private) holds doctor's one-frame hardware decode and
  encode probes, the Vulkan device listing through FFmpeg's
  `AVVulkanDeviceContext` with its own `#[repr(C)]` declarations of the
  few Vulkan structs it reads, and `capture_ffmpeg_log`, which collects
  what FFmpeg logs while doctor runs a check or `probe` reads a file (a
  thread-local `tracing` subscriber that passes everything on, beside one
  that wants nothing and lives as long as the process, so that `tracing`
  asks every subscriber, the capture's among them, whether it wants a
  callsite another thread reaches first). It ends
  any unfinished line before and after, so that each captured line is
  whole and is the run's own.

The other modules are safe Rust:

* `probe`: what FFmpeg reports, plus our own checks. MP4/MOV files go
  through `mp4::Mp4Tree::damage()`: a top-level box cut off by the end of
  the file, including a cut header; malformed boxes, among them a box
  whose size is 0 below the top level, which the standard allows only for
  the last top-level box (in `moov` and the small top-level containers
  the reader loads, such as `udta` and `meta`; fragments are not read); a
  handler that disagrees with its sample entry; sample tables checked
  against each other and against the `mdat` ranges; a box type that isn't printable
  text where only registered types belong (in `moov`, `trak`, `mdia`,
  `minf`, `stbl`, `stsd`, `edts`, `dinf`, `mvex`, `tref`, the known sample
  entries, `sv3d` and `proj`),
  where four zero bytes pass only as a sample entry's all-zero last box,
  QuickTime's terminator; a `moov` child under another printable type
  whose payload starts with a `tkhd` (a renamed `trak`, whose payload is
  kept whatever its size); an `sv3d` without `svhd`, `proj` or
  `proj/prhd`, which FFmpeg ignores, and a sample entry's child under
  another printable type whose payload starts with an `svhd` (a renamed
  `sv3d`); and a `mvhd` or `mdhd` timescale FFmpeg can't use. Each FFmpeg
  stream is matched to its `trak` by track ID (by position when IDs repeat
  or are missing), and a video or audio `trak` that FFmpeg reads as
  another kind is damage. A video or audio stream FFmpeg could not set up
  (no codec, frame size, sample rate or channels, or no pixel or sample
  format though FFmpeg has a decoder, which `ffi::find_decoder` looks up
  by the codec id as an int) is damage when its track has samples and its
  sample entry is a codec FFmpeg reads (`mp4::is_known_codec`), and a
  warning otherwise, since FFmpeg may simply lack the codec. Otherwise
  probe opens the stream's decoder from its codec parameters, on one
  thread, and closes it: a refusal is damage, unless the error says FFmpeg
  lacks a feature (`ENOSYS`, `AVERROR_PATCHWELCOME`,
  `AVERROR_EXPERIMENTAL`), and a codec with no decoder in this build is a
  warning. `probe::Undecodable` holds the reason and decides which it is.
  A file FFmpeg reads as MOV/MP4 that the strict read refuses is read
  again with `FirstBox::Any`, which accepts any valid first box. Matroska
  files are checked against their Segment length, also when FFmpeg can't
  open them, so that one cut short before its tracks is `truncated`. No other container
  gets this far: `open_input` refuses them by name (D24). `probe` runs
  inside `hwprobe::capture_ffmpeg_log` and keeps FFmpeg's warnings and
  errors in `ProbeReport.ffmpeg_log`, apart from `damage` and `warnings`,
  or in `ProbeError.ffmpeg_log` beside the `MediaError` when it fails.
  `ProbeReport.structure` records how much was checked (`full`, `length`
  or `none` with a reason), and `damage` lists what was found. Each
  entry of `damage` and `warnings` is a `Problem`, a stable code from
  `probe::codes` with a message (D27): damage is `truncated` for the
  cut itself and `damaged` otherwise. `ProbeReport::failure()` says why
  a report fails the file, and `ProbeError::code()` why the file could
  not be read, refining the `MediaError`'s code from what probe found
  (a file FFmpeg can't open is `truncated`, `damaged` or `not_media` when
  probe can tell why, and `open_failed` otherwise). A read error of the
  file itself is `MediaError::Io`, never damage.
  `ProbeReport.path` serializes as lossy UTF-8, and its durations and
  start time as `Time`s. The CLI fails on any damage (D15).
* `mp4`: the box reader, with fixed limits (DECISIONS D15).
* `nal`: whether an H.264 or HEVC packet, length-prefixed as its `avcC`
  or `hvcC` says, holds a picture FFmpeg's decoder flags a keyframe: an
  IDR picture or a reference picture whose recovery point counts no
  frames, or an IRAP picture of HEVC's base layer (D29).
* `spherical`: Spherical Video V1 and V2 and SA3D, read from the boxes and
  written as box bytes.
* `inject`: adds or replaces boxes in the first video and audio sample
  entries, fixing sizes and chunk offsets, written atomically through
  `core::fs::TempFile`'s `persist_replace` (D16). It
  refuses input that `Mp4Tree::damage()` finds damaged, and, when it
  shifts chunk offsets, an edited `moov` whose re-read warns. It replaces
  only a regular file at the output.
* `encode`: `Mp4Writer`, one video stream from planar YUV (4:2:0, 4:2:2
  or 4:4:4 at 8 or 10 bits, tagged with any colour, optionally behind an
  edit list, with its own timestamps or cropped on the left, which
  FFmpeg's `h264_metadata` or `hevc_metadata` filter writes into the
  SPS, `ffi::CropFilter`) and optional planar-f32 audio,
  written atomically like `inject`, which also means it refuses an
  output that isn't a regular file; and `remux_to_matroska`, a stream
  copy into Matroska. The synthetic media generator uses them today;
  M2's export builds on the writer.
* `decode`: `VideoDecoder`, which decodes one video stream in order, in
  software or on a `HwDevice` (single-threaded, with spare surfaces,
  `open_hardware`), and hands out frames in system memory, downloaded
  into its pool. It
  reads only its own stream (the others are discarded), holds back a
  packet flagged corrupt until the next read, and ends a damaged file with
  an error after the frames it could decode (D13). A cut is a file that
  ends before what its index lists for the stream (MP4), or before the
  end its Matroska Segment's size gives. `open_cancellable`
  stops reading when a flag is set, and `skipped_packets` counts packets
  skipped as invalid data. On a device it opens a decoder that can use the
  device and never falls back to software (D3, D14); any error there that
  isn't a refusal is `HwFailed`, never damage (D30). For `seek` it also
  seeks (clearing a read failure, not a refusal, D29), says where a seek
  landed (and the pts of a keyframe landed on) and the last packet read
  (dts, else pts), the least lag of a keyframe's pts behind its dts, the
  last keyframe the file holds when its index lists more than the file
  does (an MP4 cut short), and as soon as reading has failed (the
  frames still to come out may follow frames the damage lost), reads a
  stream's first packets' timestamps and seeks back, stops at packet and
  frame boundaries on a `StopToken`, and skips non-reference frames until
  a packet at a given pts, counting the packets sent meanwhile. A decode
  from the stream's first packet, once packets were sent, runs on a
  decoder opened afresh, unless the first packet's NAL units (`nal`) or
  FFmpeg's flag on the first frame say it starts at a keyframe; a reopen
  that fails is `HwFailed` on a device, and otherwise an error until a
  seek (D29). It says where its last error came out: the last packet
  sent, and the errors since.
* `backend`: the traits everything above media opens media through (D29):
  `MediaBackend` (`probe`, `open_video`, `open_audio`) and `VideoDecode`
  (`seek`, `next_frame`, `catch_up`, events and stats), with
  `VideoRequest`, `SeekMode` and `SeekOutcome` (the frame, its
  `Exactness` and the `SeekCost`), `VideoStreamInfo` (origin, timing,
  frame count, layout, colour, sphere mapping) and `VideoFrame`. A
  `VideoFrame` holds an FFmpeg frame or planes made without FFmpeg,
  implements core's `VideoPlanes` without copying, shares its layout
  (`Arc<PixelLayout>`), counts the buffers it keeps (`bytes()`, by
  `AVBufferRef` size, for the cache's budget), and carries its `run`
  (begun at a demuxer seek, or at the first frame after catching up
  skipped frames) and `seq` (its place in decode-output order in the
  run, which every frame decoded takes), so that frames of one run with
  consecutive `seq` are known to be adjacent. `FfmpegBackend` opens a
  confined decoder in software or, for `DecodeMode::Hardware`, on VA-API
  or Vulkan Video: on the request's device, or on the backend's own of
  that kind, opened once on its render node the first time a decoder
  asks and shared, as is the error when it can't be (D30). `open_audio`
  opens `audio`'s `FfmpegAudio` (below). With the `fault-injection` feature,
  which only synth's tests turn on, a request can fail a frame as the
  device would. The types that cross threads are checked `Send`, and
  `Sync` where they are shared, at compile time.
* `seek`: `FfmpegVideo`, the `VideoDecode` on `VideoDecoder`, with the
  frame-exact seek of plan section 3.3 (D29), which drops the leading
  pictures of the keyframe a seek lands on, frame-index addressing
  (`frame_address`, `seek_frame`) and the stream's timing facts (constant
  rate from `stts`, `ctts` and an edit list that shows the track once, or
  from a snapped Matroska default duration that the first 64 blocks and
  the Cues keep to; the end of the stream from the container, else the
  last frame's interval; the frame count from the MP4 index; the mapping
  from the track's spherical boxes, or for Matroska and WebM from FFmpeg's
  spherical side data). Streams whose timestamps tie or go
  backwards seek by the tie rule, the latter by decoding from the start.
  Playing on, `next_frame` says a failed read once, as a `Damaged` event
  with its cause, before the first frame the decoder drains after it or
  before the error (D13). Any damage is said once from one seek to the
  next, however often decoding meets it (D29).
  It converts frames of a format that isn't uploaded as it is through
  swscale, once announced with `DecoderEvent::Converted` (D30). On a
  device, frames stay there until handed out: a seek holds its best
  candidate as a device frame and downloads only the one it returns.
  `fell_back` has a software decoder take over a failed hardware one's
  place, so that it goes on from the frame after the last one returned.
* `fallback`: `Fallback::Software` (D30). A device that can't be opened,
  turns the stream down or fails on its first frame has the stream
  opened in software; one that fails later has it reopened in software
  (`FallbackVideo`), once, with a seek it failed in done again, which
  doesn't say again the damage the device's attempt said. Either
  way a `tracing::warn!` and `DecoderEvent::FellBack` say why, and every
  frame after is `DecodePath::FellBack`. With `Fallback::Fail` the error
  is returned.
* `audio`: `FfmpegAudio`, the `AudioDecode` behind `open_audio` (D35).
  Its own confined demuxer and decoder hand out packed f32 at the
  output's rate and channels in chunks on the clip's axis (sample `s` is
  clip time `s / rate`, 0 being the video's first frame): AAC's priming
  and the last frame's padding gone, edit lists applied, audio before 0
  dropped and audio after it led by silence. Nothing from before the
  stream's first sample, where its open found it, is handed out, even
  when a seek decodes it again: a Matroska CodecDelay's priming, which
  FFmpeg 8.1's and 9.0's demuxers drop at open only (M3.5). Mono is
  duplicated, stereo passed through, first-order ambiX decoded to two
  cardioids, the rest mixed down by swresample, and stereo spread to the
  output's channels.
  The resampler starts only on a grid of input samples whose phase a
  decode from the start has, so a seek, which decodes from 100 ms
  before its time and drops what comes before round(at × rate), gives a
  sequential decode's samples. A coarse time base (Matroska's
  milliseconds) is snapped to where the frames' sizes put them.
* `hw`: which render node hardware decoding runs on, the GPU's that
  renders: by the PCI bus id wgpu gives its adapter, else by its vendor
  and device ids, else `/dev/dri/renderD128`, over a sysfs root that
  tests fake; `--render-node` overrides it (D30).
* `color`: `resolve`, the colour default rules (D30): a frame's codes,
  as FFmpeg's ints, become the `ColorInfo` the renderer uses, with an
  `assumed` flag for each field a rule filled in (siting only where the
  chroma is subsampled).
* `detect`: camera and layout guesses from container structure, each with
  its evidence.
* `doctor`: the capability checks and the fixes (D18). A failed check
  names its `fault`: this FFmpeg build (`ffmpeg`), the driver refusing or
  failing (`driver`), or the driver giving a wrong picture or stream
  (`wrong_output`). The embedded one-frame bitstreams are in
  `crates/media/fixtures/`, whose README gives the commands that
  regenerate them byte for byte.

`MediaError` has fourteen variants: `Io`, `NotAFile`,
`UnsupportedContainer { path, format, description }` (FFmpeg would read
the file with a demuxer outside `DEMUXERS`; the message names it and the
containers Spherecut opens), `Open`, `NestedOpenRefused { path, url }`
(FFmpeg tried to open something else while opening the file, which
`io_open` refused), `Decode`, `NoDecoder { path, codec }` (this FFmpeg
build has no decoder for the stream's codec), `PictureTooLarge` (over `MAX_PIXELS`),
`HwUnsupported { path, kind, refusal: HwRefusal }` (the device can't decode
this stream; software may), `HwFailed { path, kind, reason }` (decoding
or downloading a frame on the device failed; software may still decode
it) and `Hardware { kind, reason: HwError }` (the device can't be
opened), `UnsupportedFormat { path, pix_fmt }` (frames
in a pixel format swscale can't convert), `NotYet { what }` (a part of
the backend not built yet, which no shipped path returns as of
2026-11-14) and `NoStream { path, kind }` (the file has no stream of the
kind asked for, such as audio). `code()` gives each a stable snake_case code for
the JSON contract, and `MediaError::CODES` lists them (D27). `VideoDecoder::open` returns `HwUnsupported`
(`NotOffered`) when no decoder for the codec can use the device, and
`next_frame` returns it when the device turns the stream down. A software
frame from a decoder that never asked for the device's format, or that
turned it down, is `HwUnsupported` too, not a `Decode` error. Once
`next_frame` has returned it, or `HwFailed`, every later call returns it
again and decodes nothing. Messages that include their cause don't also return it
from `source()`, so `{e:#}` prints each cause once.

`spherecut_media::init()` initialises FFmpeg once and installs the log
bridge. FFmpeg's own log level follows what the `tracing` subscriber
accepts for target `ffmpeg`, so a subscriber installed after `init()`
should call `sync_ffmpeg_log_level()`.

## The CLI's JSON contract

`spherecut_agent::contract`, re-exported as `spherecut_cli::contract`
since A1.4 moved it below the CLI, builds what `--json` prints (D27, and
`docs/cli-json.md` field by field): one envelope per run, `{"schema",
"ok", "result"?, "error"?, "warnings"}`, with `schema` such as
`spherecut.probe/1`. probe's result is `{"files": [...]}`, one
`ProbeFile` per path, doctor's is its `DoctorReport`, and frame's is a
`FrameResult` (`spherecut.frame/1`), present only when the PNG was
written. `Exit` holds the exit statuses: probe and doctor use 0 to 2,
and frame also 3 (a device or codec it needs is missing) and 4
(cancelled), mapped from its error's code by `frame_exit`. `codes` holds
the CLI's own codes and `codes::warnings` frame's warnings; `all_codes()`
adds `MediaError`'s, probe's and `RenderError`'s. `main.rs` parses with clap's `try_parse_from`, so that a
command line that doesn't parse is a document too under `--json`
(`wants_json` looks for `--json` before any `--`), and writes the
document with `Envelope::to_line()` after the run. The module needs
only serde, serde_json, core and media.
Under `--json`, a panic hook writes an `internal` document in the run's
schema (`schema_for`) unless the document has started, and `main` exits
1 after any panic, parsing included; a flag keeps the run to one
document. Debug builds panic on `SPHERECUT_DEBUG_PANIC` (`main`,
`thread` or `usage`) for the contract test. `spherecut call` prints its
`spherecut.call/1` envelope through the module too, and the agent's
tools reuse its codes.

## `spherecut frame`

`crates/cli/src/frame.rs` renders one frame of a stitched equirect into
a PNG (M1 plan section 5, D27), in the plan's order; since M3.5 also a
camera's pair of lenses, stitched on the GPU since M3.7, or on the CPU
under `--reference` (below). Steps 4 to 8 are `spherecut_agent::still`'s
since A1.4, so that the agent's `look` renders its tiles the way frame
does and frame's tests cover that path; frame keeps its flags, its
output file, SIGINT and its JSON:

1. clap parses the flags, `--time` through `core::TimeSpec` (exact
   decimals, `m:s` and `h:m:s`, rationals, `Nf`), and
   `FrameArgs::check` refuses what clap can't (a `--fov` past the
   projection's limit, `--fov` or a morph with `--projection equirect`,
   `--morph-to equirect`, `--reference` with `--filter aniso`):
   `usage`, exit 2;
2. the output is checked before any work (`check_output`): something
   there is `output_exists` without `--overwrite`, and a directory, pipe
   or device, or a name ending in `/` or `/.`, is `not_a_file` either
   way;
3. `cli::interrupt` installs the SIGINT handler, then a
   `core::fs::TempFile` is created next to the output (D16), so a first
   Ctrl+C always finds the handler there to drop it; the rest runs on a
   worker thread named `frame` while the main thread polls the handler's
   flag every 10 ms (below);
4. with `--project` (M2.5, D51), the project and its media load as
   `render` loads them, and the sequence's frame at the time asked for
   (sequence time) gives the file, its stream, the source time to seek
   to, the output's size and the frame's views (`render::output::
   frame_views`, with the sequence's motion blur), and the filter is the
   export's; then probe, through the confinement (D24), picks the stream
   (`--stream`, else the first video stream that isn't a cover picture)
   and refuses a file not tagged as an equirect (`not_equirect`, naming
   what it is) unless `--equirect` (which a project's clip implies);
   probe's damage becomes warnings, and so do its `bad_trailer`
   warnings. A camera's pair (layout `insta360_dual_fisheye`, without
   `--equirect`, `--stream` or `--project`) leaves this list for
   `Job::run_pair`: `still::check_pair` first, so that a pair that can't
   be stitched is refused before any GPU is opened (on a host with no
   GPU too), the GPU of step 5 unless `--reference`, then
   `Still::open_pair` with the GPU, the decoder `--decoder` names (each
   lens decoded as any stream is, under `--reference` too, and a decoder
   that isn't there `hw_unavailable`, exit 3), `--zero-copy`'s imports
   or path B's copies, and `PairOptions` from the flags
   (`--geometry` applied over `still::pair_stitching`'s entry, the
   tune's q from `--stitch-distance`, `--seam`'s `RigDebug`), both
   tracks' exact seek (`StillPair::seek`), `StillPair::render` (on the
   GPU through `StillRenderer`'s pair, the weights and the seam
   difference read back linear and coded with no OETF; on the CPU
   reference under `--reference`), then steps 9 and 10 with
   `result.stitch`. A pair that can't be stitched (no calibration, or
   one that can't be read) is `not_equirect`, with `--lens 0|1`'s
   hint. `--lens N` on a pair instead opens track N's stream as an
   equirect would be opened and draws it flat (`Draw::Coded`) on either
   renderer. The pair's flags on any other file are `usage`;
5. `Gpu::headless` takes the adapter `--adapter` (or
   `SPHERECUT_ADAPTER`) names and checks `--size` against its limit,
   unless `--reference` renders on the CPU;
6. the decoder opens on `media::hw::render_node` for that GPU's ids
   (D30), with `--decoder` choosing the mode (D39: `auto` is VA-API with
   `Fallback::Software`, or software at once when the node isn't there);
7. an `Exact` seek, or for `--frame N` on a variable-rate stream a count
   from the first frame; `AfterLast`, or a target the stream's time base
   can't hold, is `out_of_range`, damage before the frame (the count's
   included) fails by its cause and damage after it is a warning; for
   `--frame N` on a constant-rate stream the frame shown must be frame N
   (`check_index`), else frames are missing there (`damaged`, or
   `out_of_range` when it is the last frame);
8. `render_still` through the views (several, averaged, for motion
   blur), or for `--reference` the f64 CPU reference
   (`reference::render`, trilinear as `render_trilinear` is, with the
   file's placement; `reference::render_flat` for `--lens`) rounded to
   the PNG's codes;
9. the PNG goes into the temporary file, which `persist_new` publishes
   (`persist_replace` with `--overwrite`);
10. one line on stdout, or the `--json` document with the `FrameResult`.

**SIGINT.** `cli::interrupt` is one of the binary's two FFI modules
(D28; the other is `cli::exit`, D44): it
asks for SIGINT's current action, and unless that is `SIG_IGN` (kept,
as for a script's background job) installs a handler with
`SA_RESETHAND | SA_RESTART` that only stores `true` in an atomic. The main thread, polling it, calls
`StopSource::shutdown()` on the first Ctrl+C, which stops the seek
between frames and raises the flag the decoder's FFmpeg interrupt
callback reads inside a read (`VideoRequest::interrupt`). The other
steps take no stop token: the worker checks between steps, so a Ctrl+C
during the render or the PNG's encode takes effect when it ends.
Whatever the worker returns after that, the run ends `cancelled` (exit 4) and the
temporary file is dropped. The handler is reset as it runs, so a second
Ctrl+C kills the process. probe and doctor never install it.

## The agent server *(A1, D43 to D46; A2, D57 to D59)*

`spherecut mcp` serves the tools of `crates/agent` over MCP on stdio;
`spherecut call <tool> '<json>'` runs one of them the same way from a
shell. The crate has no `unsafe`.

- **`rpc`**: the JSON-RPC reader, the session (revisions, lifecycle),
  and a FIFO of calls for two workers, each call with a `CallCx` (its
  deadline, 50 s; its stop token, which FFmpeg's interrupt callback
  sees; progress). A reaper answers `timed_out` for a call stuck 2 s
  past its deadline and replaces its worker (D44).
- **`tools`**: the tool list (each schema hand-written in
  `docs/agents/schemas/`, `include_str!`ed, checked by `schema`'s
  validator before an op runs) and the dispatch to `ops`. A result is
  its JSON plus any images; `text::sanitize` goes over every result.
- **`roots`**: every path an agent names is opened with `openat2`
  beneath a read or write root, and media reads the descriptor through
  `/proc/self/fd` (D45).
- **`ops`**: `probe` (summaries, folders a page at a time), `look`,
  `analyze`, `check` and `doctor`. look opens the file through `still` (frame's core: probe,
  the decoder D39 picks, the seek and the render, shared with `spherecut
  frame`), decodes each time once in order, renders every tile of that
  time from the frame on the one GPU a process keeps (made on the first
  call, made again if lost), draws the tiles and their labels on an RGB
  canvas (`image`, with the 8×8 public-domain font in `font`), and
  encodes it as JPEG (`media::encode_jpeg`) or PNG within the image
  budget. Since M3.7 a camera's pair whose calibration reads opens as
  `frame` opens it (`Still::open_pair` on look's GPU), and every mode
  but raw and seam draws the GPU's stitch, a stitched equirect tile
  under 160 px wide rendered a whole number of times larger and scaled
  down by area (`image::shrink`); a pair without a calibration is shown as its
  lenses, with `no_calibration`. Since M3.13 mode seam draws no stitch:
  at each of the seam's four places it draws lens A and lens B alone
  (`StillPair::set_rig_options` to `RigDebug::Lens0` and `Lens1`) and
  their difference, `|A − B| × DIFF_GAIN`, from those two tiles, and
  gives each time's reading of the seam (`seams`: `StillPair::reading`,
  `seam::read` of the CPU strips at `tier_for`'s spec, with its line and
  its hint). doctor with a file opens it the same
  way and reports the decode path look gets. analyze (D46) cuts a
  stretch into buckets whose edges are fractions: `timing` reads the
  stream's packets (`media::packets`) without decoding, `motion` decodes
  through `still` as look does and compares each frame's 64×32 luma with
  the last, and `audio` decodes every channel at the stream's rate
  (`FfmpegAudio::open_raw`) on the video's clip time. Each stops at a
  bucket's end before the deadline and says where to go on from. check
  (D46) reads only probe's report: rules that always run (nothing
  damaged, the projection fits one eye's picture, V1 and V2 agree, SA3D
  fits its track) and a target's (YouTube 360, from its help pages as
  fetched on 2026-10-30; flat 16:9 or 9:16; archive), each with its fix,
  under 2 KiB.
- **Projects** (A2.2, D57): `ops::project` reads a project's summary
  or one part, or creates one of a probed video; `ops::edit` applies
  edits as one step of the history and takes an agent's step back.
  Each call opens the project's folder through `Roots::project_folder`,
  loads, takes the lock (`edit`, `undo`, `create`) for that call only,
  and saves through core's `ProjectFolder` (project and history
  together, refused if the file changed since the load). Edits are
  core's `Edit` values; a pass turns A1's times in `at`, `start` and
  `end` into the file's, with frames at that time's axis, before the
  typed read. `reference` is the edit reference: every op with an
  example against one fixture project, served as `project`'s `edits`
  part and applied by the tests (since M3.9 with a camera's media, 12,
  for the stitch ops' examples). `tools` lists `edit` and `undo` only
  with a write root. Since M3.9 `create` of a camera's file makes its
  two-lens source with media's `camera_source`, and `edit` expands
  `set_source`'s camera form by reading the file beneath the roots
  (D57: the server reads files, the agent never does), refusing a
  whole source whose calibration isn't the file's
  (`calibration_mismatch`). Since M3.16 `edit` also takes
  `apply_profile`, the server's own op with no `Edit` of its own, which
  the reference lists after `Edit`'s (`reference::SERVER_OPS`): the
  server opens the stitch profile at its path beneath the roots and
  records the one edit it stands for, the profile named as provenance
  (D73); again the server reads the file, the agent never does.
- **Render jobs** (A2.4, D58): `ops::render` checks a render (the
  project loads, its media is the file it recorded, the output and the
  range, the export's `prepare` and free space for `needed_bytes`) and
  queues it in `jobs`, answering within a second with its id;
  `ops::job` reports, waits (one call at a time, with progress) or
  cancels, and checks the finished file once. `jobs` is the table: one
  `mcp-render` thread runs the queue (at most 4 waiting, each output's
  name reserved while queued), the last 16 ended jobs are kept, and ids
  are `j<tag>-<n>` with a tag per server. Since M3.15 (D72) the table
  holds a second kind, an exposure match (`ops::exposure`), for which
  `edit`'s Auto `set_stitch` reserves room (`Jobs::reserve`) before its
  step is saved, so a full queue saves nothing and a refused edit gives
  the room back, and which it queues (`Jobs::submit_analysis`) only
  once the step has saved and the project's lock is dropped, measuring
  the project as saved; it runs on the same thread and queue with no
  output, and is reported, waited on and cancelled by `ops::job` with
  no check. A job stale before it starts (its media's tune, pair or
  gains changed since the edit, or the media gone) fails `stale_basis`
  at once, having decoded nothing, and a cancel sent while it waits for
  the project's lock after its analysis ends it within one try of that
  wait (`LOCK_TRY`, 100 ms, within `LOCK_WAIT`'s 2 s), recording
  nothing. A job holds its output's
  folder (`Roots::output`) and its media as descriptors, and the export
  reads and writes through `/proc/self/fd` (`ExportJob::exact`,
  `Project::reading_media_from`). `rpc::serve` ends the jobs with the
  server: `Tools::cancel_all`, then `Tools::shutdown` within
  `EXIT_GRACE`. `spherecut call` refuses both tools, and `edit`'s Auto
  `set_stitch`, whose job would end with the call.
- **A project's frames** (A2.5, D59): `ops::sequence` loads a project
  and its media as `render` does (since M3.11 a camera's pair opened
  stitched by its source, and what the export refuses refused in its
  words, for `look`, `compare`, `check` and `render` alike),
  maps the render's times to its frames (`Frames`) and renders each
  through `frame_views_at` with the export's filter at any size, so
  `look` with a `project` shows the render's frames (in mode seam,
  since M3.13, the project's own pair opened by
  `Still::open_project_pair` with its source's rig and gains, as the
  export would open it, and no `sequence::Renderer`, since a renderer
  renders the export's views, not lenses), and
  `ops::compare` measures a file against another or against a
  project's render (luma PSNR and SSIM from `render::compare` at the
  file's size in 16 bits, the worst and the means, a sheet of the
  worst, partial at the deadline). `check` with a `project` runs its
  rules on the `ProbeReport` of the file a render would write, from
  `spherecut_export::planned`.
- **`contract`**: the CLI's JSON contract (D27), here since A1.4 so that
  `still` can return its errors and the CLI re-exports it.
- **Teaching** (A1.7, A2.6): `initialize` gives the instructions (the
  conventions, the cheap-first order and the way to make a video, each
  tool by name, under 1,500 characters), and `SKILL` is the Agent Skills
  file (`skill/spherecut/SKILL.md`, five recipes, the fourth reframing a
  clip through a project and a render, the fifth fine-tuning a camera's
  stitch) that `spherecut agents install-skill` (the CLI's `skill`)
  writes to `$XDG_DATA_HOME/spherecut/skills/spherecut` and links into
  `~/.claude/skills` and `~/.agents/skills`. `docs/agents.md` is the
  user's guide, and tests keep its limits and codes in step with the
  code; `tests/recipes.rs` replays the recipes within their budgets.

## Coordinates and conventions

* World and camera space are right-handed: **+X right, +Y up, −Z forward**.
  The centre of an equirect frame is forward.
* Longitude `atan2(x, −z)`, latitude `asin(y)` (the shader takes it as
  `atan2(y, |xz|)`, the same angle, for its precision at the poles).
  Equirect `u = 0.5 + lon/2π`, `v = 0.5 − lat/π`, `v = 0` at the top.
* Normalised image coordinates `(u, v) ∈ [0, 1]²`; texel centres at
  half-integers.
* Stored rotations are unit quaternions (`glam::DQuat` on the CPU). A view
  orientation `q` maps view-space rays to world space: `world = q * view`.
  The UI may show yaw/pitch/roll, derived on display.
* A lens or virtual camera looks down its own −Z axis.
* Yaw, pitch and roll (`sphere::orient::Ypr`): yaw > 0 turns right, pitch
  > 0 looks up, roll > 0 rolls the camera clockwise, and
  `q = R_y(−yaw) · R_x(pitch) · R_z(−roll)`.
* An output pixel `(i, j)` has its centre at `(i + 0.5, j + 0.5)`, from the
  top-left corner. `sphere::pixel::to_lens` maps a point of a `w` × `h`
  view to the lens's `p = (2x/w − 1, (1 − 2y/h) · h/w)`, so `p.x` runs from
  −1 to 1 across the width and `p.y` up.

## Time

All stored time is exact (`spherecut_core::time`):

* `Rational`: reduced `i64/i64`, checked arithmetic in `i128`.
* `Time`: seconds as a `Rational`; timeline positions are `Time`.
* `FrameRate`: positive `Rational` (`30000/1001` for 29.97).
* `FrameTime`: a `Time` that is a frame of a video stream, in clip time
  (0 at the stream's first presented frame), with the frame's index from
  that frame when it is known (constant frame rate, or counted).
  `FrameTime::at(rate, n)` is n / rate.
* Streams keep integer PTS in their own timebase; conversion to and from
  `Time` is explicit about rounding. Variable-frame-rate sources are
  addressed by PTS, never by frame index.
* A decoded stream has two axes (D29). Its pts axis is the stream's own
  ticks of `time_base`; `origin_pts` is the pts of its first presented
  frame, whatever an edit list or B-frame delay does to it. Clip time is
  `(pts − origin_pts) × time_base`, so clip time 0 is that frame. A seek
  to clip time `at` looks for the frame with the greatest pts at or
  before `origin_pts + ⌊at / time_base⌋`, and frame N of a constant-rate
  stream is found at `(N + ½)` frame durations, which survives a
  container that rounds timestamps (Matroska's milliseconds).
* Serialized (D27), a `Rational` or `FrameRate` is the string `"n/d"`
  (`"n"` for an integer), which `Rational` also parses with `FromStr`; a
  `Time` is `{"exact": "n/d", "seconds": float}`, and a `FrameTime` adds
  `"frame"` when it has an index (a null one reads as none). Reading
  ignores `seconds`, so every one reads back exactly. probe's container
  times are FFmpeg's container timestamps, not clip time
  (`docs/cli-json.md`, "Two timelines").
* `TimeSpec` (`core::timespec`) is what a person types for a time:
  seconds with exact decimals, `m:ss` and `h:mm:ss`, a fraction, or a
  frame number with `f`, parsed by `FromStr` without `f64` and never
  negative. A frame number is counted from the stream's first presented
  frame; on a constant-rate stream `frame` seeks to it at `(N + ½)`
  frame durations, and on a variable-rate one it counts frames from the
  start (`media::seek::frame_address`).

## Rendering

Built in M1 slice 3 for equirect sources (`spherecut-render`, DECISIONS
D31; the golden images that hold it, D32, are under Testing tiers);
since M3.7 a camera's lens pair is stitched in the same pass (D66), and
stabilization joins it in M4.

```
VideoPlanes ──Uploader──▶ GpuFrame (slot) ──Projector──▶ LinearTarget ──Encoder──▶ screen or Rgba8Unorm
 (CPU planes)  write_texture   canonical planes   project.wgsl    Rgba16Float,       encode.wgsl
               or belt,        + mips, Source     ray, LOD,       linear light       (sRGB OETF)
               ingest, mips    uniform            sample, colour                     │
                                                                                     ▼
                                                     render_still: readback ──▶ Image (RGB 8/16-bit, PNG)
```

* **`Gpu`** is one wgpu device on Vulkan, chosen by `AdapterChoice`
  (`Auto`, `Cpu` for lavapipe, or a name); `Gpu::headless` makes one for
  `frame`, tests and benchmarks, and `Gpu::from_parts` wraps a device.
  `GpuCaps` says what it can do (timestamps, anisotropy, its largest
  texture). A lost device, or an error no error scope caught, is
  returned by `Gpu::check` as `gpu_failed`, which every entry point calls
  first; nothing panics in wgpu's error handler. All device creation is
  in one function, which asks for DMA-BUF import where the adapter has
  it (`GpuCaps.dmabuf_import`, slice 5b); the GUI opens its device there
  too, with `Gpu::for_window` before the window, and hands it to eframe
  through egui-wgpu's `WgpuSetup::Existing` (D31). `Gpu::headless_shared`
  and `for_window_shared` open it through `render::vkshare` instead,
  with Vulkan Video's extensions and queues for FFmpeg (slice 5b's path
  B); `Gpu::shared_video` gives the handles and the copier, or why the
  device couldn't be shared.
* **Slots** (`GpuFrame`, for a `SlotShape`) hold a frame's planes as
  canonical textures: `R8Unorm`/`Rg8Unorm` for 8-bit planes, and
  `R16Float`/`Rg16Float` holding code / (2^b − 1) for deeper ones, each
  with an area-weighted mip chain capped near 64 pixels (an 8-bit
  level's means of codes worked out in integers and rounded in the
  shader to the nearest code, ties to even, which a driver that converts
  to nearest, as Vulkan asks, stores as that code, and a deep level's to
  the nearest half, which every driver stores as it is, D31), plus the
  frame's `Source` uniform: its colour matrix, chroma
  siting and where it sits on the sphere (`Placement`: sv3d crop, stereo
  eye). Of a stereo frame a slot holds the shown eye alone
  (`Placement::shown`), so the other eye never bleeds in.
* **`Uploader::upload`** copies a frame's planes into a slot
  (`write_texture`, or a staging belt), runs the ingest pass that turns
  deep integer planes into f16 and the mip passes, and submits once,
  never waiting. Every plane is checked before any is written, so a
  refused frame leaves the slot as it was. A frame already on the GPU
  can fill level 0 itself, then call `Uploader::record_mips` and
  `GpuFrame::set_source`.
* **Zero copy** (slice 5b, D25): `render::dmabuf`, render's one `unsafe`
  module (D28), imports a VA-API frame's DMA-BUF layers as textures
  (`R8Unorm`, `Rg8Unorm`, `R16Uint`, `Rg16Uint`, one a plane), once the
  driver has said, through ash, that it takes the format's modifier
  from a DMA-BUF at that size. `Uploader::upload_imported` copies the
  8-bit planes GPU to GPU into the slot's level 0 and runs deep ones
  through the ingest pass, then the mips, as `upload` does. Each frame
  is imported afresh; `Importer::import` gives an `Imported` handle that
  borrows the frame, so the frame outlives the handle (F120), and the
  caller keeps the frame until the GPU work that read it is done (a
  pair's still holds both lenses' imports until its render is done).
  Path B: `render::vkshare` opens the device shared, planning a decode
  queue and two compute queues wgpu never uses, one FFmpeg's and one its
  `Copier`'s. The copier copies a Vulkan Video frame's planes, under
  FFmpeg's frame lock and its timeline semaphore, into a buffer of its
  own; `Copier::order_before` makes wgpu's next submission wait for the
  copy, and `Uploader::upload_from_buffer` fills the slot from the
  buffer as the copy path does from its staging. What a device needs to
  be shared (its extensions, Vulkan 1.3, a decode family and a compute
  family with two queues besides wgpu's) is planned by `core::vkplan`,
  which media's doctor uses too, so that doctor's `shared_decode` is the
  renderer's answer (slice 9).
* **`Projector::record`** draws a `SourceRef` through a `ViewParams`
  (orientation and `Lens`) into a `LinearTarget`: one equirect frame's
  slot, or since M3.7 a lens pair's two slots, by track, with the rig
  they are stitched by (the stitch on the GPU, below). For an equirect,
  per pixel a ray from the lens, rotated into the world, its equirect
  uv, an LOD from central differences of the direction, a trilinear (or
  anisotropic) tap of each plane, and the 3×4 colour matrix and the
  sRGB EOTF. Pipelines are keyed by `Filter`, `DebugMode`, pass
  (project, flat or strip) and `SourceKind` (`Equirect` or `Rig`), and
  built on first use or ahead of a draw (`prepare`, `prepare_flat`,
  `prepare_rig`, `prepare_strip`), outside the map's lock. An equirect's
  draw binds the view (group 0), its slot (group 1) and the sampler
  (group 2), as before M3.7; a pair's binds the view with the rig at
  binding 1 (each `LinearTarget`'s `rig_group`), block 0's slot, the
  sampler with the caps uniform and a cap texture
  (`layouts::sampler_caps`: until M3.20 one of the projector's four
  caps-off groups) and block 1's slot (group 3). `record` refuses a
  debug mode the source has no form for (4 to 7 with an equirect
  frame), and a pair whose rig doesn't read tracks 0 and 1, one each,
  or was packed for slots of other sizes than those bound.
  `Projector::record_strip` is the strip pass (`fs_rig_strip`): one lens
  of a pair unwrapped about the seam on `StripSpec::dir`'s grid.
  `Projector::record_flat_unchecked` is the flat pass (`fs_flat`, slice
  8): the picture's own texels through the clamp sampler, for the raw
  view and `StillOptions.flat`, against `reference::render_flat`.
  `GpuTimers` time the projection with timestamps inside the encoder
  where the device has them, read back a frame or two late and never
  waited for.
* **`Encoder::draw`** writes a linear target's pixels one to one into a
  render pass's attachment with the sRGB OETF, rounded in the shader to
  the attachment's codes (at 10 bits, and into an f16 attachment, to
  halves), which a driver that converts to nearest, as Vulkan asks,
  stores as they are, packed to f16 first or not (D31),
  at an origin, for egui's frame (slice 7) or an offscreen texture.
* **`render_still`** (and `StillRenderer`, which keeps its pipelines)
  does all of it headless and reads back an `Image`: 8-bit through the
  encode pass, 16-bit or linear from the linear target. `StillRenderer`
  keeps a slot for each of a pair's tracks, and since M3.7 its
  `render_blurred` and `render_yuv` (below) take `SourceFrames`: one
  frame (`One`), or a lens pair with its `Rig` and the frame's gains
  (`Pair`), each picture a `LensFrame`, its frame and where its planes
  come from (`PlaneSource`: the frame's bytes, `Imported` textures, or
  path B's `Buffer`). A pair is packed before any upload, and each lens
  goes whole into its track's slot by its own path. `render`,
  `render_imported` and `render_copied` stay one-frame wrappers, and
  `strips` draws both blocks' strips through the strip pass, with
  `seam::strip_coverage`'s validity.
* **For export** *(M2.3, D49)*: a `ViewParams` also says what it
  renders (`out`: the lens, or the whole sphere as equirect, turned by
  its orientation) and may be framed (`Framing`: the lens spans a
  rectangle of the target and goes on past it, dimmed, for the
  reframer). `YuvConverter` (`yuv.wgsl`, compute) turns a linear target
  into an encoder's planes in a storage buffer (NV12, P010, I420 or
  I010; BT.709 limited range, chroma sited left, rows padded to 256
  bytes). `Blur` adds each of a frame's views into a `vec4<f32>`
  storage buffer and writes the mean back into the target.
  `output::frame_views` gives an output's size and a frame's views from
  `ViewAnim::at` (the shutter's, with blur), and `frame_views_at` the
  same at another size (a draft's); `StillRenderer::
  render_blurred` and `render_yuv` render them, and so does the export
  (M2.4), so the parity reference and the export render one frame.
* **`reference`** is the same projection in f64 on the CPU, with the
  GPU's storage formats emulated (equirect output, framing and the
  blurred mean too), and `yuv::reference` the YUV pass's; the Tier 1
  tests compare the two on lavapipe.
* **The stitch on the CPU** *(M3.4, D65)*: `reference::render_rig`
  stitches a lens pair through a `sphere::rig::Rig` in f64, as the
  shader does since M3.7: for each lens the parallax-corrected ray, a
  footprint from the pixel's own rays and its LOD, the mask, trilinear
  taps, the lens's gain in linear light, and the blend by the rig's
  weights. Each lens's band is centred where it sees the seam, at c_b =
  90° + δ_b (F025, D64's note of 2026-11-14). The weights sum to 1
  wherever a lens covers: where no feather weighs a direction that a
  lens covers, the covering lens nearer its band's centre, by θ_b − c_b,
  takes it whole, ½ each at a tie (the smaller θ where δ_0 = δ_1;
  `Rig::weights`, D63's note of 2026-11-10 and D64's of 2026-11-14), so
  the stitch is black only where no lens covers, and `fs_rig`'s `weigh`
  copies the rule. `RigDebug` writes a lens alone, the weights or the
  seam difference instead (the plan's debug modes 4 to 7).
* **The stitch on the GPU** *(M3.7, D66)*: `shaders/rig.wgsl`, appended
  to `project.wgsl` in one module (`layouts::PROJECT_WGSL`), adds
  `fs_rig`, which copies `render_rig` as built, and `fs_rig_strip`, one
  lens unwrapped about the seam (`ViewUniform::strip`), beside
  `fs_project` and `fs_flat`. `render::rig::pack` is the one place a
  `Rig`'s f64 numbers become the shader's f32 (`RigUniform`, by
  calibration block, for the slots' own sizes and with the frame's
  gains). A pair draws every debug mode (`DebugMode::RIG`): 4 to 7 as
  `RigDebug` writes them, and 3 the LOD of the lens that weighs more
  (`reference::rig_lod_map`). `fs_project`'s layout is unchanged and
  holds no rig global (`fs_project_holds_no_rig_global`). D66 has the
  uniform's fields, the bind groups, the departures from the plan and
  the tests.
* **A pair made ready once** *(M3.4, D65)*: `reference::LensPair` is a
  pair's two pictures with their mip chains in f64, and nothing of a
  rig. `render_rig_of` and `seam::strips_of` take the pair and, with
  each call, the rig; `render_rig` and `strips` make a pair and call
  them, to the same pictures and strips bit for bit. The chains are
  most of what a strip or a small picture costs (11 to 17 ms a pair of
  768², about half a second and 470 MB a pair of 3840²), so whatever
  tries many rigs on one pair of frames, as the fit will, makes the
  pair once.
* **The seam instrument** *(M3.4, D65)*: `seam` measures a stitched
  pair through the CPU reference, never through the shader it will
  judge. `band_weights` and `lens_coverage` are the masks for
  `compare`'s weighted metrics. `strips` unwraps the band about the
  seam through each lens alone, on `StripSpec::dir`'s grid, and marks a
  sample outside its lens's mask invalid; `strip_coverage` gives those
  marks with no picture sampled, for a strip drawn another way on the
  same grid (the shader's strip pass since M3.7). `bin_shifts` measures
  in each 5° of azimuth how far one lens's picture sits from the other's
  (a coarse NCC search, then Lucas–Kanade steps), in degrees, with the
  bin's 2 × 2 information, its NCC, each lens's contrast and the log
  gains. `signature` fits eight harmonic terms to the bins, each of
  which a wrong geometry of one kind leaves, and gives each term's
  standard error. The fit that reads them is M3.6's.
* **What a bin and a term say** *(M3.4, D65)*: a bin is in one of three
  states. It is invalid where it has nothing to measure a shift from,
  and its shift is NaN, never a zero. It is valid without information
  where its texture doesn't stand clear of its mismatch (the noise
  floor, 3 times 1 − NCC, over the patch and over its interior by
  itself): a flat patch under noise settles on its noise, so the bin
  keeps its shift, NCC and log gains, counts in the median NCC, and
  `signature` fits nothing to it. Or it is valid with information
  (`BinShift::informed`). The information holds the texture's shape
  and leaves out its contrast and the noise's scale, and `valid` says
  nothing of whether the two patches show one thing, so a reader
  weighs a bin by its information and gates it on its own `ncc`. A
  term is NaN only where the bins leave the fit short of rank; bins on
  one side of the ring leave it finite and worthless, and only
  `Signature::term_se_deg` tells the two apart. The estimator's floors
  were set on synthetic strips and have met no footage.

The caps *(M3.20, D76)*: `render::caps` loads a media's nadir and zenith
patch PNGs (`load_patch`: at most 16 MiB and 4096 a side, checked
against the cap's fingerprint, premultiplied linear f16 with its mips
built on the CPU), packs each pole's numbers into the 128-byte
`CapsUniform` (`pack`), and makes a media's GPU copy, `MediaCaps`: the
uniform, a `texture_2d_array` cap texture with a layer a pole, and the
four `layouts::sampler_caps` group 2 bind groups, made off the UI
thread where the PNG loads and passed through `SourceRef::Rig { caps }`
or `SourceRef::EquirectCaps`. The cap step runs in `fs_rig` after the
source, in rig space, and in `fs_project_caps` (`shaders/caps.wgsl`,
appended to `PROJECT_WGSL`, `SourceKind::EquirectCaps`) for an
equirect, in debug mode 0 only; `fs_project` is unchanged.
`StillRenderer::set_caps` draws them on every still, and the CPU
reference has the same step (`reference::CapsRef`).

What is still planned *(M3 on)*: `fs_eac` for the GoPro EAC pair
(M3.18); the poles' caps (`fs_project_caps` and each media's caps
groups) were built in M3.20 (D76, above);
the stabilization rotation applied by the viewer (M4.9; the export,
`frame` and agents' renderers turn by `S⁻¹ · q` in the uniform's `rot`
since M4.8, D109);
and the colour pipeline in float before the output (M7). Stitching,
stabilization and reframing then happen in one pass shared by the
viewer and the exporter, and an intermediate equirect exists only as
the output of a 360 export.

## Export *(M2.4 and M2.5, D52)*

`spherecut_export::Export::start(ExportJob)` checks what needs no work
and runs the job on its own thread, which spawns two more:

```
decode (a stream or a pair) ──2──▶ render (StillRenderer, YUV pass) ──2──▶ encode + mux (job thread)
  exact seek to the trim's start,     the clip's views at n/rate,       the encoder's planes (uploaded
  each source frame held for the      the equirect or the pair, into    to a VA surface for VA-API), the
  output frames it covers             NV12 or P010 for VA-API,          trim's audio between frames,
                                      I420 or I010 for software         into a locked TempFile
```

The encoders are tried in order (M2.5): with `auto`, the codec's VA-API
encoder on the render node of the GPU that renders, then its software
one. A VA-API encoder that fails to open or on a frame in its first
second starts the video again in software from frame 0, and the
`Report`'s `fallback` says why; later failures fail the export. The
decode is VA-API on the same node going on in software (D3). A camera's
pair (D69) decodes its two lenses through two download decoders
stepped in turn on the one decode thread, on K1's path: Vulkan Video
where doctor's decode checks say it decodes the lenses' format, else
VA-API where they say VA-API does, else software, each going on in
software if it can't. The decode stage zips the two by clip time,
failing `lenses_apart` where a pair's two frames aren't at one time, and
the export ends where the player ends the pair, at the shorter lens's
end, with `lens_short` in the viewer's words; the render stage draws
the pair through the project's rig and its gains at the pair's time.
The report says where frames were decoded (lens 0's, for a pair). Each
stage adds its busy time to
an atomic counter as it goes (`StageTimes`: decode, render, readback,
encode with the video's flush, and the last pass), so a slow export
names its slow stage.
`spherecut render` drives this handle from the command line (D51), and
`spherecut frame --project` renders a sequence's frame through the same
`frame_views` the render stage uses.

The channels hold two frames each, and one `StopSource` stops all
three. Once the muxer has finished, one last pass of media's injector
(`inject::rewrite_into` with `Finish`) writes the finished file beside
it with V2 and `SA3D` for 360, the V1 `uuid`, no video edit list and
the moov first; `check::check` reads it back through the probe (codec,
size, frames, duration, rate, layout, the spherical boxes, the audio),
then a second time through FFmpeg's own demuxer, `probe::demuxer_view`
(its spherical side data, its "ambisonic 1" layout for ambiX, and no
complaint of a spherical box in its log), and only then is it persisted
at the output. A failure at any step, or a cancel, removes both
temporary files. Before it starts, the export sweeps its folder of a
killed export's temporary files (their locks are free, D16) and refuses
a disk with less free space than two copies of the size estimate.
`Progress` counts frames muxed and then the last pass's bytes; the
`Report` holds what was made and each check passed. `prepare` (the
preset, the frame plan, the encoders) and `needed_bytes` (two copies of
the estimate) are public so that the agent's `render` refuses what
`start` would before it queues (D58), and `planned` (the file the last
pass checks for, and the audio choice) so that `check` with a project
checks what a render would write (D59);
`ExportJob::exact` takes the output path as given, never following a link at it, for a
path through `/proc/self/fd`. The sweep takes files older than
`core::fs::SWEEP_AGE`, 10 s.

The app's export (M2.7, D55) renders on a GPU device of its own on the
window's adapter (`Gpu::beside`; M2.10, D56), so it shares no wgpu
lock, queue or submit gate with the window, only the GPU. With
`SPHERECUT_EXPORT_DEVICE=window`, or when a second device can't be had,
it renders on the viewer's device and queue, as M2.7 ran it.
Its `ExportJob` carries a `Pace`, shared with the UI: each UI pass says
whether the viewer plays and whether a drag runs. While the viewer
plays, each of the export's stages (decode, render, encode) starts no
frame until it stops (`Pace::stand_aside`, M2.10e), Cancel and a UI
that stops passing for 100 ms aside. While a drag runs, the render
stage waits before each frame for the UI's next pass,
or 100 ms at most, and its renderer keeps its jobs short
(`StillRenderer::share`, M2.10, D56): one submission in flight, a view
larger than 4K in bands of 4K's pixels, the readback in copies of 16
MiB. Each UI pass also says
whether the viewer has two frames ready beyond the one it shows, and
while a drag runs and it hasn't, the export's decode, render and encode
stages each wait before a frame's work (`Pace::yield_to_viewer`, 100 ms
at most), so the viewer's decodes go first on the GPU's video engine.
Its decode on VA-API drains as the player's does
(`ExportJob::vaapi_drain`, "The VA-API drain" below), since its
downloads free their staging buffers in the window's process too.
No thread but the UI's
waits for the GPU through wgpu's `Device::poll` wait, which holds the
lock a present takes: they use `Gpu::wait_for_submitted`, which polls
without waiting.

## The GUI *(M1 slices 7 and 8)*

`spherecut` with no command (`spherecut-app`, D33, D36):

* **Startup.** `run` finds a display by winit's rule (else exit 3,
  `no_display`), opens render's device with `Gpu::for_window` and an
  FFmpeg backend on that GPU's render node, and hands the device to
  eframe (`WgpuSetup::Existing`, one sample, no depth). eframe's creation
  callback marks the UI thread (`core::blocking`), puts
  `ViewerResources` into egui-wgpu's callback resources (the one write of
  that lock, before any frame), reads the saved tiles and settings,
  starts the `Player` with the device's audio, and opens the first file
  given.
* **One frame** is eframe's `logic` then `ui`. `SpherecutApp::logic`
  polls the player's events and snapshot, the doctor's job and the
  panes' jobs (never waiting) and picks the frames to show
  (`Player::present`); eframe runs it alone while the window is
  minimized or occluded, so playback goes on hidden, and `ui` runs it
  when nothing did (kittest). `ui` draws the menu, the notices, and the
  tiles: the viewer (the picture
  over the transport bar, or the strip with a project) beside the side
  panel's two tab rows. It
  asks for a repaint while anything moves (playback, a seek, a switch, a
  scrub) and every 50 ms while a job runs; the player's repaint
  callback wakes it when a frame comes up.
* **The viewer.** The picture's rect is rounded inward to whole physical
  pixels and inset by one (`viewer::pixel_rect`). `Player::present`
  gives the slot to show, and the paint callback's `prepare` projects it
  into the viewer's own linear target, of the rect's pixel size, only
  when its `DrawKey` (the slots and the frames in them, the view, the
  filter, the debug mode and the rig's revision; one stream's frame
  repeats its slot and frame, `DrawKey::one`) differs from the last one
  drawn, or the size changed; `paint` encodes
  the target one pixel per pixel into egui's pass. A projection counts
  as drawn once `paint` ran after it: egui-wgpu drops what `prepare`
  recorded when the window's surface can't be acquired. `prepare`
  records without `Gpu::check`, so the UI thread never polls the
  device. A 30 fps clip on a
  144 Hz display projects 30 times a second.
* **A camera's pair, stitched** (M3.10, D70). When
  `AppState::stitched` holds (the probe has answered for the file the
  player holds, the table stitches its camera, the project's media is a
  dual fisheye with a rig built, the pair is open in the order its
  source names its tracks, the lock is `Locked` and View ▸ Raw lenses is
  off), each pass takes the pair's two lenses, by track, where
  they are at one clip time, and packs the doc's rig once for those very
  slots (`render::rig::pack`, under the source's gains at that time); the
  viewer and the overview both project that through `SourceRef::Rig`.
  The rig is `Doc.rig`, `(Rig, rig_rev)`, built again by
  `Doc::sync_rig` (from `reframe_tick`, after the making, loading and
  stitching jobs) only when the source, the tune in use (a Stitch pane's
  preview, else the source's; `Tune::default()` under
  `AppState.controls.default_tune`, rung 5's control) or the lenses'
  sides change, and `rig_rev` in the `DrawKey` redraws on a tune change.
  A pass without both lenses at one time shows the placeholder, never
  one lens or two times as one picture (D67). A refusal of the builder or
  the packer raises a Rig notice in its words and the `Lenses` notice
  beside it, and lets the rig go, so the pair shows as its lenses until
  it is replaced.
* **The camera half of the open** (`source`, M3.10). The making job,
  beside the fingerprint, asks `source::make`, through media's
  `camera_source`, what the file is (`CameraSource`: not a camera,
  stitched, no calibration, refused, or a camera the table doesn't
  stitch), so the UI thread never reads a trailer: a stitched one makes
  an untitled project whose media is its dual fisheye source; the others
  make none and say why, and so does a camera's file whose first lens
  can't be opened (the making ends with that open's notice). The window's source edits are `source`'s: "Stitch
  it" (the `StitchIt` notice's button, for an equirect media of a
  camera's file), "Treat as equirect" (Edit menu; for a file shown flat
  only for its tag it makes the project instead, M3.19), Swap lenses and the
  table's geometry when it supersedes the stored one (11.4), each one
  `set_source` and one undo step through `AppState::edit`.
* **The Stitch pane** (`stitch`, M3.10, D70), the lower row's third
  tab: the source's geometry with its status and evidence, read-only,
  Swap lenses and the table's button; the conventions as switches behind
  Advanced, each one `set_source` (a fitted canvas map or fitted
  extrinsics shown as a line that wraps under the grid); lens A and lens B (calibration blocks 0 and 1,
  the track in each heading) with their yaw, pitch, roll, centre, radius
  and FOV; the seam's width, its distance in q and in metres with ∞,
  each lens's band where the rig makes it other than the width (its
  least and greatest width round the seam, `band_range`), and the seam
  view, which sets the viewer's debug mode and edits nothing. Each
  number is the Inspector's `number()`: held, it previews on a clone of
  the project through core's `Gesture`, the doc's `tune_preview` feeding
  the rig; released, it is one `set_stitch` of the whole tune. With no
  pair it says why in one line. Since M3.13 (`fine_tune`, D70) it has two
  buttons under the seam view. Measure seam, disabled while the viewer
  plays ("Pause to measure the seam"), reads the seam of the frames
  on screen on a worker (its own `SlotStrips` at `tier_for`'s strips, then
  `seam::read`) and shows the reading's line, its px rms over the bins
  with information and their count where some matched without it
  ("36.8 px rms on 14 of 34 bins; …"), and, under it, its hint
  ("Mostly roll: drag lens B along the seam"), a reading dropped when the
  project, the rig or the frames on screen change. Estimate distance
  decodes about 2 s of the master around the playhead in software on a
  worker, standing aside before each frame while the viewer plays
  ("Waiting while the viewer plays") on `AppState.estimate_pace` (its
  fit, which follows, runs on), with a Cancel button, and sets q in one
  `set_stitch` labelled "Estimate distance", its line ("Distance 1.50 m
  (q 0.667/m) from 5 frames") saying where q was clamped, where the fit
  stopped at its nearest, q 3 ("the fit's nearest: the scene may be
  nearer"), and "(undone)" while its step is undone. It refuses a scene
  past its reach, about 1 m⁻¹ from the q set now, or a seam a turn of
  lens B leaves out of line (`PastReach`), and fewer than 8 of the 24
  sectors measured (`TooFewSectors`), in the fit's words; an answer
  that lands after the stitch changed is dropped ("The stitch changed
  while it ran: press it again"). Since M3.15 (`exposure`, D72) the
  Exposure line follows: "Exposure:", the stored mode as three radio
  buttons, Off, Fixed and Auto, and the ratio the stored gains take out
  at the frame on screen ("lens B / lens A: red 1.050, green 1.000, blue
  0.952"). Fixed adds Match now, disabled while the viewer plays ("Pause
  to match"), which measures the ratio from the two frames on screen
  and records it as one step, "Match now"; a ratio past ln 16 in a
  channel records nothing and shows validate's words, where Auto clamps
  its track there (`gain::to_f32`). Auto records nothing until
  its analysis answers: "Analysing the exposure… 12 of 272 samples", or
  "Waiting while the viewer plays" on `AppState.exposure_pace`, with
  Cancel, then one step, "Exposure match", and its line ("Analysed 272
  samples of the file, 6 exposure changes among them"). A track measured
  under another tune of the lenses says "Measured under another stitch:
  used until it is analysed again" beside Analyse, and an edit that
  leaves it so reruns the analysis once the window has been quiet for a
  second, never on an undo or a redo; opening a saved project arms no
  rerun (`exposure::loaded`, from `poll_loading`), so a stale track
  there waits for Analyse. An answer that lands after the stitch
  changed is dropped, as Estimate distance's is. A new camera project
  starts its analysis as it opens, and is dirty once its "Exposure
  match" lands. Since M3.16 (`profile`,
  D73) the pane ends with the Profile line: "Profile: <name>" or "none", Apply… (the
  camera's stitch profiles listed on a job, a corrupt one disabled with
  its error), Save profile as… and Use for this camera (marking the
  profile last saved or applied, an applied one while the project
  still has it, under an Info notice naming it), every stitch profile
  read or write off the UI thread (list, save and mark on a profile
  job, a new project's default on the making job), a disabled button
  saying why; and a new project of a camera's file opens with its
  serial's default stitch profile as its first step, the doc clean,
  under a notice whose Undo takes it back while that step is the top
  one.
* **Input.** A drag grabs the world direction under the pointer and
  keeps it there, level (Ctrl: free); on a stitched pair, since M3.13,
  an Alt-press within 8° of the seam where lens B sees the point turns
  lens B so that the point follows the pointer along the seam, and
  Shift+Alt's vertical drag from such a press sets the distance,
  0.005 m⁻¹ a point, each
  previewed and one `set_stitch` on release, cancelled by Escape, a lost
  drag, play, a seek or a step (an Alt-press elsewhere is the plain
  drag), the view held still meanwhile (`AppState::view_held`: the view
  keys, the wheel and a pinch do nothing) after a change of the view's
  under way is kept as its own step; scrolling and `zoom_delta` zoom
  about the pointer; double-click plays or pauses; the keys of the Help
  menu step, jump, seek to the ends, reset the view, zoom and switch the
  projection. The pointer is mapped through the rect `prepare` draws
  into, so the point under it is the pixel drawn there at any scale.
  Scrubbing seeks to keyframes while the pointer moves, the latest
  superseding the one before, and exactly once it rests 150 ms or lets
  go; the bar shades the cache's spans (`FrameCache::try_ranges`).
* **Notices.** The doctor runs on a worker at startup on the rendering
  GPU's node; its errors and warnings become banners with the fix and a
  Copy button, and its whole report is the Doctor tab's. The app adds its
  own issues (a CPU adapter, no audio device, no anisotropic filtering)
  and turns the player's events into notices (a fallback to software, a
  file without audio, a file that can't be opened or decoded, the GPU
  short of memory or lost, a cache too small). A notice of a kind shows
  once and stays dismissed; a file's notices go with it, and the
  machine's (the doctor's, the adapter's, a failed GPU, no audio device,
  a dropped slot) stay.
* **Files.** The Files pane lists a folder on a worker (folders first,
  then the video extensions and project files, hidden files left out)
  in place of a file dialog, and remembers the last folder.
* **The reframer** (M2.6, D54). `AppState::reframe` holds the open
  project (`doc::Doc`: the `Project`, its `History`, its file, the
  selected keys) and the jobs that make, load and save one, polled each
  frame by `reframe_tick`, which also gives the player the trim as its
  `PlaySpan`. Opening a video makes an untitled project from the view
  on screen. Each frame the picture first notes any change of the view
  (`watch_view`), then sets the keys' view at the presented frame's
  time unless a change is under way (`apply_keys`); a change becomes
  key edits when it ends, or a look-around. The viewer draws a flat
  output's frame (`Framing`) and maps the pointer through it. The strip
  (`timeline::strip_ui`) draws under the picture, collects what its
  input asks for and applies it once drawn, every edit one undo step
  through `AppState::edit`.
* **The reframer, part 2** (M2.7, D55). A drag in the curve editor,
  a number being changed in the Inspector, or a 360 output's front
  being turned changes a preview the `Doc` holds (`Doc::anim` and
  `Doc::output` give the view as shown), and one `AppState::edit` on
  release; any edit, undo or redo drops it. The curve editor (`curves`)
  samples the tracks once per two points and rebuilds a dragged key's
  orientation with one angle changed (`doc::with_angle`), keeping the
  neighbours' spins (`follow_spin`). The sphere overview (`overview`)
  draws its thumbnail through a paint callback of its own
  (`OverviewCallback`) with the viewer's projector, flat, into a
  texture redrawn only when the frame or its size changes. Since M3.10
  (D70) a pair shown stitched is its own thumbnail, stitched through the
  pass's packed rig at no less than `overview::STITCHED_MIN_PX` (160)
  physical pixels wide, with the band where both lenses weigh shaded and
  each lens's axis ringed by egui's painter from the rig
  (`overview::rig_marks`, made again only when `rig_rev` changes); a
  file shown as its lenses has no thumbnail. The export
  window (`export::window`) edits the sequence's output and export
  settings, checks audio copy on a job (`export-audio`), starts the
  export on a job (`export-start`) from a clone of the project, then
  polls the `Export` each frame (`export_tick`) and asks for a repaint
  every 100 ms while it runs; at exit a running export is cancelled and
  dropped on its own thread (`export-stop`), which `run` joins with the
  jobs. A drag's end checks for Escape (`app::escaped`), which lets it
  go unkept; after the panes have drawn, `let_go_of_lost_drags` ends any
  drag egui no longer has (its widget gone mid-drag). A viewer drag on
  a key keeps its turn's way with `Doc::follow_look`, the viewer's
  sticky spin, as the curve editor does.
* **Shutdown.** `on_exit` tells the player's threads to stop and leaves
  the player and the jobs' threads (`jobs::Threads`, which also holds
  those of jobs given up for newer ones) for `run`, which joins them
  after the event loop, off the UI thread: the player with 2 s, the jobs
  with 3 s.
* **Never blocking.** `crates/app/clippy.toml` bans the blocking calls
  (locks, waits, `recv`, `join`, `sleep`, file reads, `Device::poll`,
  `block_on`, `Player::join`); workers and the code around the event loop
  that make them say why. The runtime guard covers the other crates'
  code the UI calls, and the GUI's `never_blocks` test runs the whole
  app on a backend that never answers.
* **The overlay** (F3 or View ▸ Overlay, slice 8, D40) is labels over
  the viewer's top-left corner, read once a UI frame from `PerfStats`,
  the snapshot and the audio output's stats, all without a lock that
  waits: where the first stream decodes and on which GPU; decode (for
  a locked pair each lens's by its stream, since M3.10) and download,
  and under them, once a VA-API decoder has drained a frame
  or failed to, the drain's mode, time and surfaces waited for;
  upload's CPU and GPU time; the projection's CPU time and its GPU time
  from timestamps (`GpuTimers`, read back a frame late, "n/a" without
  `TIMESTAMP_QUERY_INSIDE_ENCODERS`, "(CPU timing)" on lavapipe); the
  viewer's size, scale and filter, and the share of the last second's
  draws that only encoded; UI frame times and hitches; frames shown,
  dropped and decode-dropped; the A/V offset's median and p95 over the
  last second; audio; the cache and the slots; RSS, minor faults a
  second and the GPU allocator's bytes, which the upload thread reads
  once a second. Sparklines show the UI's and the stages' last samples.
* **Settings** (File ▸ Settings…, slice 8, D40) are kept in eframe's
  storage beside the tiles: the cache's MiB or automatic, the decoder
  (automatic, software, VA-API or Vulkan Video only), the GPU slots,
  the A/V offset, anisotropic filtering and the overlay. A change
  reaches the player at once (`Player::set_config`). `--cache-mb` and
  `SPHERECUT_FRAME_CACHE_MIB` win over the cache setting, which the
  window then shows as theirs and greys out. A stored copy out of range,
  or from an older version, loads with its values brought into range
  and the missing ones at their defaults.
* **The raw view** (slice 8, D40) shows a source that isn't equirect,
  or a camera's lenses that aren't shown stitched, flat: a column
  per stream, each picture as large as its aspect fits and centred,
  black around it (render's flat pass, `Projector::record_flat_unchecked`,
  into a `LinearTarget` per column, painted under a scissor each). A
  drag does nothing there. The file opens on its best stream; when the
  Info pane's probe finds two or more video streams of one size (cover
  art aside), the app opens it again with all of them. Since M3.8 two
  such streams, as a camera's two lenses are, open as one locked pair
  (`Player::open_locked`, D67), shown only as pairs of frames at one
  clip time; three or more still open side by side with
  `open_streams`. Since M3.10 (D70) a locked pair with a calibration
  the table stitches and a rig built is stitched, no raw view
  (`AppState::raw_view` is false when `AppState::stitched` holds), and
  the raw view stays for View ▸ Raw lenses (a view setting of the
  session, never saved, which draws each lens's 90° and θ_max circles
  over it, `viewer::lens_circles`) and for a pair that can't be
  stitched, each with a notice that says why: a lock refused (the
  player's `LockRefused`, by its field), no calibration a stitch reads,
  a camera the table doesn't stitch (in the table's own words), a source
  `validate` refuses, a rig the builder or the packer refuses, or a
  project that treats the file as one picture or whose source is a
  camera's EAC pair. Lenses open in another order than the source names
  them are never stitched. While the lock is still pending the raw view is chosen, but nothing of
  the pair is drawn and no notice is raised (M3 plan section 9). The lock's
  events are held with the open they came in and judged by the first
  fresh snapshot (`AppState::judge_lock_events`), so a last file's
  never lands on the next.
* **The smoke run** (`spherecut --smoke <clip> --smoke-out <json>`,
  hidden, slice 8, D37 and D40) drives the app from its own passes
  (`smoke::SmokeDriver`): it opens the clip with the default settings
  and the overlay on, waits for its first frame (for a camera's file,
  until nothing of its open is pending, the pair is locked or refused,
  and the picture that will play is painted: the pair stitched, or its
  lenses with Raw lenses asked or a notice that says why), plays it for
  `--smoke-seconds` or to its end, gathers every stage's samples as they
  come (`PerfStats::samples_after`), takes a screenshot
  (`ctx.request_screenshot`, downscaled to 960 pixels wide), writes
  `spherecut.smoke/1` (`docs/cli-json.md`) and closes the window. The
  files are written on a worker. The stored settings and layout are
  neither read nor written. A watchdog thread ends a run whose window
  has had no UI pass for 15 s (a locked screen, slice 9), writing a
  `timed_out` document that says whether eframe's logic still ran, and
  exits 1. With `--smoke-export <MP4>` (M2.7) it exports the clip's
  first 2 s once settled, plays on while it runs, and waits for it to
  end; the document's `export` holds its outcome and the run's numbers
  over the time it ran. hw-test's Tier 2 `gui_smoke` runs it on each clip in the
  desktop session it finds, unless logind says it is locked, and
  kittest runs it with no compositor. Three more hidden flags (D40) let
  a run see the UI while decode falls behind: `--smoke-decoder` plays
  on the decoder named, `--smoke-decode-floor-ms` lets each stream hand
  out at most one frame a floor, and `--smoke-control-ui-waits`, the
  control, makes each pass of the UI's logic wait for the next decoded
  frame (at most `CONTROL_WAIT`, 250 ms), breaking D34's rule on
  purpose and only under `--smoke`. The document's `asked` says which
  of them the run had; hw-test's Tier 2 `gui_decode_behind` runs them
  (below, "Testing tiers"). Two more (M3.10, D70) play a camera's file:
  `--smoke-raw-lenses` turns View ▸ Raw lenses on from the first pass,
  and `--smoke-yaw DEG` turns the first view key DEG in yaw from where
  it looks, one undo step, the run starting once that view is painted
  (a run that can't turn it plays unturned, with a warning). The
  document then says whether the pair was shown stitched at every pass
  it played (`stitched`) and each stream's own decode times
  (`streams[].decode_ms`); `gui_smoke` plays clip 8 stitched with
  `--smoke-yaw 90`, so that the seam is in view, and the X5 raw view
  with `--smoke-raw-lenses`, and clip 8 once more with its exposure
  analysis pending (`--smoke-exposure`, M3.17). The VA-API copy path's stall shows in the
  document too: `vaapi_drain` names the drain the player ran with
  (`SPHERECUT_VAAPI_DRAIN`, `download` by default, "The VA-API drain"
  below), and unless it is off `drain` says what the drains waited for:
  on paths that never drain (software and Vulkan decode, path A's
  exported frames) it is there with no waits and zero counts, and
  `unavailable` counts VA-API decoders that found no `vaSyncSurface` to
  call. The `drain` stage has samples only where a decoder drained.
  With the diagnostic `SPHERECUT_GATE_PROBE=<ms>`, off by default, the
  run starts the gate probe (`render::GateProbe`) as it starts playing,
  which every period waits at the submit gate (D41) as the uploader
  does, submits a clear of a 256-byte buffer of its own on the viewer's
  queue and times it to wgpu's work-done callback, and `probe` lists its
  jobs slower than 8 ms while the run played, to set beside the late UI
  passes.
* **The caps** *(M3.20, D76)*: `app::caps` follows the shown media's
  caps through every edit, undo and redo. A change of a pole's kind,
  path or fingerprint reads its PNG again on a job (`CapLoads`, never
  the UI thread; the tests' hold `Controls.caps_hold`), which also makes
  the media's `MediaCaps`; a change of numbers alone updates the
  uniform in place with no file read. `DrawKey.caps_rev` makes a change
  draw anew. The viewer, the overview (a capped equirect re-projected
  at identity) and the LRV proxy (the master's caps over the LRV's
  halves) draw them; a patch that can't be drawn leaves its pole
  uncapped under the `CapPatch` notice. The window's
  export reads its patches on the export's own thread. The Inspector's
  Caps section (`app::cap_controls`) sets them: a choice is one
  `set_caps` at once; a number is the Inspector's `number()`, shown while
  held through `Doc.caps_preview`, which `app::caps` follows in place of
  the stored caps, and one `set_caps` when let go; a PNG's path is read
  on a job (`render::caps::fingerprint_patch`), and is stored with its
  fingerprint once it decodes.
* **The timeline prototype** (`spherecut --timeline-proto`, hidden,
  M2.2b, D53) is the toolkit check's (D26): `proto::TimelineProto`, on
  the device the viewer would take, draws 500 seeded clips on 6 tracks
  with their own thumbnail textures and lets them be moved with
  snapping, ripple trimmed, scrubbed, zoomed and panned. With
  `--proto-out` a script (`TimelineProto::script`) adds its input to
  each pass's raw input (eframe's `raw_input_hook`), and the run writes
  `spherecut.timeline-proto/1` and a screenshot as the smoke run does.
  It shares only eframe's setup with the app (`run::native_options`).
  hw-test's Tier 2 `gui_proto` judges it, and kittest runs it.

## Threads *(as built in M1)*

* UI thread: egui, never blocks on decode, disk or GPU readback; the
  runtime guard and `crates/app/clippy.toml`'s bans hold it to that
  (slices 5 and 7, below and under the GUI).
* Decode workers per open source, feeding a bounded frame cache (slice
  5, below).
* Audio (slice 6, below): the output's clock is the playback clock, and
  video presentation follows it.
* The GUI's jobs (`app::jobs::Job`, slices 7 and 8): a named thread per
  piece of work the UI would otherwise wait for, whose result the UI
  polls each frame: `doctor` (the startup check), `probe` (the Info
  pane), `files` (a folder's listing), `smoke-out` (the smoke run's
  PNG and JSON), the reframer's loads, saves and file checks (M2.6),
  and the export's `export-audio`, `export-start` and `export-stop`
  (M2.7). A job whose thread panics or can't start is lost,
  which the UI reports, and at exit
  `run` joins them beside the player's threads, with 3 s. The smoke
  run's `smoke-watchdog` is the one thread never joined: it ends with
  the process, or ends the process itself (above). The gate probe's
  `gate-probe` (it submits) and `gate-probe-poll` (it polls the device
  every millisecond) run only with `SPHERECUT_GATE_PROBE`: the smoke
  run's `smoke-out` job stops and joins them; a run that fails drops
  the probe, and they end by themselves.
* *(planned, M2 on)* Background workers for thumbnails, waveforms,
  proxies and export, each with progress reporting and cancellation
  tokens.
* Cancellation: `core::cancel`'s `StopSource` hands out
  `StopToken`s by generation; starting a new generation stops the older
  tokens, as a new seek stops the last one, and shutdown stops them all
  and raises the flag a decoder's FFmpeg interrupt reads (D13, D29).
* Built in slice 4: `spherecut frame` does its work on one worker
  thread while the main thread polls the SIGINT flag every 10 ms and
  shuts the `StopSource` down on the first Ctrl+C (`spherecut frame`,
  above).
* Built in slice 5 (D34), in `spherecut-playback`:
  * **Data flow.** A file's frames go one way: each video stream's
    `decode-v{i}` worker (on the decoder `playback::decoder` picks from
    doctor's checks) puts decoded frames into the `FrameCache`; the
    `upload` thread copies the ones the presenter will want into the
    `SlotRing`'s GPU slots; `Player::present`, on the UI thread, picks
    each stream's slot for the next refresh; and the viewport draws it
    (slice 7; the Tier 2 benchmarks' offscreen target until then).
    Commands go the other way, on unbounded channels, each request with
    a `StopToken` of a new generation; what the threads did comes back
    through the slots' atomics, a status read with `try_lock`, events
    and `PerfStats`.
  * **The UI thread never blocks.** The GUI marks its thread with
    `core::blocking::mark_ui_thread()`, and test harnesses mark theirs.
    Every helper that can block calls `may_block(what)` first: the
    frame cache's lock and waits, the player's status lock, a channel's
    `recv`, a thread's `join`, file I/O, opening, probing, seeking and
    decoding media, opening a GPU device, and the readback with its
    `Device::poll`. On a marked thread that panics in debug and test
    builds, and is logged once in release builds. The `Player`'s
    methods for the UI thread only send on unbounded channels, `try_lock`
    and use atomics.
  * **The threads.** Per player, one `upload` thread for its life. Per
    open, a transient `open` worker (it picks each stream's decoder,
    running doctor's decode checks once if it must, opens the file's
    audio (slice 6, below), clears what the file before left, and
    starts the decode workers), and a `decode-v{i}` worker per video
    stream. A request (a seek or a step) goes to every stream's worker
    with a new `StopToken` generation, which stops the one before at
    its next frame or wait.
  * **The frame cache** (`playback::FrameCache`, a `Mutex` and a
    `Condvar`) sits between the decode workers and the upload thread.
    It holds `Arc<VideoFrame>`s by stream and clip time, linked by run,
    within a budget sized from the memory available and any cgroup
    limit (`playback::budget`, a cgroup's use being its working set),
    rechecked every 5 s on the upload thread with the cache's own
    frames counted as free, leaving 1 GiB available where it can. A worker's
    frame ahead of the playhead past the window waits for room, in
    20 ms slices that check its `StopToken`. A frame at or behind the
    playhead never waits, and the frame a request landed on is pinned
    while that request is the target. A seek into frames a run holds is
    answered from it, and decoding goes on from its end. A step's worker
    moves the playhead to where it starts, then frame by frame. Frames
    still on a decoder's surface (zero copy, slice 5b) are held to
    `SURFACE_CAP` a stream, the window one fewer, on top of the budget,
    since the decoder's pool has only so many.
  * **Zero copy** (slice 5b, D25, `PlayerConfig.zero_copy`, set by
    `SPHERECUT_ZERO_COPY`: Vulkan Video's frames by default, VA-API's
    too with `1`, none with `0`): on a device that imports DMA-BUFs, and
    with VA-API's asked for, a VA-API stream's worker asks for DRM PRIME
    frames, and the upload
    thread imports their planes (`render::dmabuf`) in place of the copy,
    keeping each frame until `Queue::on_submitted_work_done` for the
    submission that read it. On a device opened shared (path B) a
    Vulkan Video stream decodes through FFmpeg's context on it, made by
    the first open that wants one, and the upload thread copies each
    frame out with the copier, waits, lets the frame go and holds the
    buffer until the GPU has read it. A refused import or copy is
    copied through the CPU, said once in the snapshot
    (`import_refused`), and the next opens ask for downloads.
  * **The VA-API drain** (`PlayerConfig.vaapi_drain`, set by
    `SPHERECUT_VAAPI_DRAIN`, `download` by default): on AMD, radeonsi
    frees a download's staging buffer inside `vaGetImage`, and the
    kernel's clearing of the freed range makes every later submission
    in the process's GPU VM, the window's frame among them, wait for the
    decodes then queued. So before each download a VA-API decoder on
    the copy path calls `vaSyncSurface` on every surface it has handed
    out a frame of, and the free finds none of its pictures queued; the
    stage `drain` times it. It waits for its own pictures only: another
    decoder on the device, as a locked pair's other lens, may still have
    pictures queued when this one downloads. Exported frames (path A)
    aren't downloaded and don't drain, but a frame path A fails to
    export is downloaded by its decoder and drains as the copy path's
    do; one the upload thread downloads after the GPU refused its import
    doesn't, and the next opens download in the decoder and drain.
    `picture`, a mode to compare against, drains after every packet sent
    too, path A's decoders included; `off` or `0` runs none of it, not
    even libva's lookup. Software and Vulkan decoders never drain. The
    window's exports drain as its player does
    (`ExportJob::vaapi_drain`); `frame`, `render` and the agents' tools,
    with no window in their process, ask for none
    (`VideoRequest::default` for stills, `ExportJob::new` for renders).
    Download is the working choice until Pat answers the question asked
    on 2026-11-13.
  * **The submit gate** (D41, `core::gate::SubmitGate`, one a device,
    `Gpu::submit_gate`): while the UI thread holds a swapchain image,
    no other thread submits to its device, since RADV makes every
    submission then a writer of that image and the compositor waits
    for it. The viewer's `prepare` closes it before egui-wgpu acquires
    the surface, its `paint` opens it 2 ms on, after egui's submit and
    the present, and the next pass's logic opens it at once; one left
    closed opens after 20 ms. FFmpeg's queue locks (`lock_queue`, ours
    on a shared device), the copier and the uploader wait at it right
    before they submit; the UI thread never does.
  * **GPU slots** (`playback::SlotRing`): 3 to 6 `GpuFrame`s, each with
    an atomic state word (Free, Writing, Ready, Shown, Dead, and a
    version). The upload thread claims a Free slot only when the ring's
    `Arc` is the only one, so no draw still holds it, uploads the frames
    the presenter will want next (from the frame at the playhead on
    while playing, as far as the frames follow on, so that frames a seek
    back left ahead past a gap wait; it, the next and the one before
    while paused), and
    frees the Ready ones no longer wanted, never the Shown one. While a
    stream's frame for a request, or with fewer than two slots a stream
    its frame at the playhead, isn't in a slot, every stream wants its
    own alone, so no stream's next frame takes the slot another needs.
    With no more live slots than streams nothing can land: slots die
    only on GPU out-of-memory, and the viewer is to treat that as a GPU
    failure. The presenter, on the UI thread, shows a Ready slot by
    compare and swap.
  * **The presenter** (`Player::present`) picks each stream's latest
    Ready frame at or before the clock's time at the next refresh, and
    after a seek keeps the frame on screen until the new one is Ready
    (with fewer than two slots a stream, each stream's goes up as it
    comes), and while playing starts the clock once the two frames after
    it are Ready too, or the stream ends. A step made while a request is on its way goes on from
    where that lands, a keyframe seek's included.
  * **Clocks** (`core::clock`): `SystemClock` and `ManualClock` read
    through a sequence lock of atomics, so the UI thread reads them
    every frame without a lock. A file's audio brings its own clock,
    which video then follows (slice 6, below).
  * **Shutdown**: `begin_shutdown` stops every token and raises the
    decoders' interrupt flag, and returns; `join(budget)` waits for the
    threads, polling `is_finished`, and says which are left.
  * **Numbers** (`playback::PerfStats`): each thread records its stages
    into rings of atomics, and the overlay reads them without a lock.
* Built in slice 6 (D35), in `spherecut-audio` and `playback::audio`:
  * **Data flow.** For a file with audio, the open worker opens an
    `Output` (the default device, else the null output) and starts
    `audio-decode`, which waits for stream 0's worker to give clip time
    0 and then decodes into the output's chunk ring: an SPSC ring of
    512-frame chunks, about 500 ms, of atomics, each chunk stamped with
    its epoch and first sample. The output's callback, on cpal's
    real-time thread (or `audio-null`'s, or a test's for the fake
    device), fills each buffer from the ring by sample index and
    anchors the clock to it. It takes no lock, allocates nothing and
    logs nothing.
  * **The clock** (`AudioClock`) is a `Clock` in a sequence lock. A seek
    or a pause starts an epoch, which the decoder seeks to and the
    callback flushes by. Playing, it waits at its base time until the
    epoch's audio plays, then runs from each callback's anchor, at most
    the latency and two buffers past it, never back. When the device is
    lost, stalls for 500 ms or brings no audio for 2 s it runs on the
    system clock, and a callback brings it back to the audio without a
    jump.
  * **`audio-out`** owns the cpal stream: it plays and pauses it with
    the clock, runs the watchdog every 50 ms, counts xruns, and on a
    lost device tries the default one again every 2 s at the same rate
    and channels.
  * **The UI thread** reads the clock through the sequence lock and the
    output's numbers with `try_lock` (`Player::audio_stats`). A preroll
    waits for 100 ms of audio queued, at most 2 s (`AudioLate`). Read a
    present's latency ahead, the clock's time is held at the last
    present's while playing, so a late callback never takes video back.
  * **Ending.** `audio-decode` and the output's thread are the player's
    (`PlayerThreads`): `audio-decode` ends with the open's token, at a
    newer open or the shutdown, which also interrupts its reads, and
    hands the output's thread over as it goes, so `join` waits for and
    reports both. Dropping an output never waits.

## Testing tiers

* **Tier 1** runs anywhere: unit and property tests, software decode and
  encode, synthetic media that the tests generate themselves (among them
  the seek oracle, `crates/synth/tests/seek.rs`), doctor run
  against lavapipe, `VideoDecoder` turning streams down on lavapipe's
  Vulkan device, and the fallback to software on lavapipe, on a render
  node that isn't there and, with media's `fault-injection` feature, at
  every frame of a software stand-in for the device
  (`crates/synth/tests/fallback.rs`). The Tier 2 backend tests check
  their own checks the same way. The renderer's tests run on lavapipe
  (`crates/render/tests/`): every pipeline, the uniform layouts, the
  mips, both upload paths, `render_still` against the CPU reference, and
  the golden images (below). The CLI's tests (`crates/cli/tests/`) run
  the binary: the JSON contract with every exit status (a Ctrl+C in the
  middle of a seek included), FFmpeg's confinement and the network
  under strace (probe, doctor, frame, render and the MCP server open no
  `AF_INET` or `AF_INET6` socket and `connect` to nothing but a Unix
  socket, D24), and `frame` on lavapipe (the Euler table, the frame code read back, every
  error row with nothing left behind, the output races, the pipeline
  goldens). The playback engine's tests (`crates/playback/tests/`) run
  on lavapipe, and on a `ManualClock` wherever wall time would make
  them flaky: the frame cache against a model of its rules, the
  engine's rules with synthetic and generated media (a 5.7K source in a
  256 MiB cache among them), a fake UI loop on a marked thread that
  must never wait, through a backend that never answers and a storm of
  seeks (`never_blocks.rs`), the Tier 2 playback benchmarks'
  harness, in software on a small clip (`tier2_playback.rs`), and A/V
  sync through the engine on the fake audio device, whose callbacks come
  at scripted instants, and on the null output (`av_sync.rs`). The audio
  decoder's tests (`crates/synth/tests/audio.rs`) check samples, seeks,
  resampling and channels on clips synth writes, and the audio crate's
  (`crates/audio/tests/clock.rs`) the clock on the fake and null
  devices. Every check has a control beside it, run every time, that
  must fail (`spherecut_testkit::control::must_fail`, D32, D60): the
  same check on input that is wrong on purpose. A control that stops
  failing fails the test.
  `cargo xtask check` runs all of it but the heavy set (below),
  against the FFmpeg pkg-config finds, in this order: rustfmt; clippy
  with `-D warnings`, then
  clippy's network lints on a scratch crate that opens a TCP stream and
  looks up a name, which must fail them; rustdoc over every crate with
  `-D warnings` last, after the caller's flags, then on scratch crates
  with a broken link, an ambiguous one and an unclosed HTML tag, which
  must fail; the build with the toolchain of `rust-version` (1.95),
  then a scratch crate a minor release past it, which must fail (the
  step is skipped, saying so, when rustup or that toolchain is missing,
  but fails under CI); compat's clippy and link (below); the Tier 1
  tests but the heavy set, after their controls on a scratch workspace
  with a failing heavy test and a failing heavy binary, which the run
  must leave out and fail once either is left in; the doc tests;
  cargo-deny, then its bans on a scratch workspace that depends on
  socket2, reqwest and tokio's `net`, which must fail; and cargo-audit
  (D1, D8, D24, D32). The heavy set (`xtask/src/heavy.rs`, a line a
  test binary) is the Tier 1 tests too slow for every check, by Pat's
  choices of 2026-12-01 (D60): render's `fit_recovery`, cli's
  `rig_fit_e2e` and export's `stitched` binaries whole, which the Tier 1
  run doesn't build, and the rung 4 end to end tests of the window, the
  CLI and agents, which it skips by name; and M4.8's stabilised end to
  end tests, by name too (export's `stabilize` but its SHA-256 vector,
  the CLI's `frame --stabilize` and Lock's `frame --project` against
  `render`, agents' locked `look`: m4-plan amendment 3 item 71, Pat's
  card answered 2026-12-02: run them before merges), and M4.9's slow window
  tests of the Stabilize pane and export's Lock ambiX test, by name
  (amendment 4 item 80, the same precedent); since D84 (Tier 1 by cost,
  Pat's choice of 2026-12-10, D82) also every Tier 1 test that took
  10 s or more on four cores, by its name or its binary whole. The Tier
  1 run is held to the everyday total (`xtask/src/cost.rs`): the times
  libtest prints for its test binaries, summed, at most 700 s,
  and the check prints the sum and the five slowest either way; its
  control is a scratch workspace whose one test sleeps 0.4 s, which a
  total of 0.2 s must fail. `cargo xtask check --merge`,
  the check before every push to main, runs it after the doc tests, each
  line as its own `cargo test -p`, which builds that package against its
  own features rather than the workspace's (so most lines build their
  own copies of the workspace's crates, 1.3 GB more in the target
  directory and about a minute more after a change), and its controls
  make the heavy step fail the scratch workspace's planted failures too;
  `cargo xtask fit-matrix` runs the fit's lines and `cargo xtask heavy`
  the set alone. A heavy test is an ordinary test, which plain
  `cargo test` runs and no Tier 2 run lists. `cargo xtask compat` runs
  clippy against other FFmpeg builds and builds and links the tests
  against each, in a target directory of its own that is deleted when
  the FFmpeg behind its prefix changes (and only while it holds compat's
  stamp), checks before and after that every library the build bound
  came from the prefix, and with `--test` runs Tier 1 against one, every
  suite of it whichever fails;
  `check` runs the clippy and the link for the prefixes
  `SPHERECUT_FFMPEG_COMPAT` lists, and says when it lists none (D2). CI
  (`.github/workflows/check.yml`, D78) runs the same
  `cargo xtask check`, and so not the heavy set, on GitHub's Ubuntu
  24.04 runner, where `CI` makes the MSRV build required, and
  `cargo xtask compat` against FFmpeg 8.1.3 and 9.0.2; it is started by
  hand until Pat turns its push trigger on, and it runs no Tier 2 test.
* **Tier 2** needs hardware or Pat's camera samples, and comes in two
  kinds (M3 plan 4.4, D60). Tier 2 tests are `#[ignore]`d with a reason
  and call `spherecut_testkit::tier2::require_*` first, which fails the
  test with a `TIER2-SKIP:` marker when a device or sample is missing,
  so a Tier 2 test never passes on a machine that lacks what it needs.
  **Tier 2h** tests need the hardware, real time or the GUI: their
  gates call `require_hw_run`, which skips unless `SPHERECUT_TIER2` is
  set, as hw-test sets it. **Tier 2c** tests need the samples and the
  CPU only, and gate on `require_samples_cpu` alone, which needs only
  `SPHERECUT_SAMPLES`, so agents run them in the cloud while they
  build:
  `SPHERECUT_SAMPLES=<folder> cargo test -p <crate> --test <file> -- --ignored <name>`.
  Their checks have controls that must fail too.
  `cargo xtask hw-test` runs both kinds. It first lists the Tier 2 tests with `cargo test
  [--release] -- --ignored --list`, then runs them with `--no-fail-fast`,
  and reports every listed test exactly once as `<binary>::<test>`: pass,
  FAIL with its output, skipped with the reason, left out by `--quick`, or
  did not run. Each test binary's exit is judged on its own, so a binary
  that crashed or died after its tests finished fails the run even when
  another binary's skip explains cargo's failure. A test that did not run,
  a failure, or a failed listing marks the run FAILED. DECISIONS D19 has
  the details. Unless `--quick`, hw-test first makes the perf clips the
  playback benchmarks play (synth's noisy 5.7K and 8K HEVC at a camera's
  bitrate, kept in `<target>/hw-media/` across runs), and after Tier 2
  it runs all of Tier 1 on the machine, the heavy set among it, as
  `cargo xtask check --merge` covers it (`--no-tier1` leaves it out). It
  reads the machine's memory right before and right after the Tier 2
  tests (the report's "## Memory", F094: `MemAvailable`, `Cached`,
  `compact_stall`, `thp_fault_fallback` and THP's `enabled` and
  `defrag`, and the change over them). The report also records the
  power settings and every render node, the display the
  GUI opens on (`WAYLAND_DISPLAY`, or from a TTY the user's one Wayland
  socket, or `DISPLAY`), the audio server, GNOME's mutter features and
  Hyprland's version (D37). Its "GUI smoke run" is `gui_smoke`'s
  (`crates/cli/tests/tier2_gui.rs`): `spherecut --smoke` for 20 s on the
  perf clips, a seam clip, the sync clip, each stitched sample and an X5
  raw file, each run's numbers and verdict in a table and its screenshot
  beside the report (`<report>-gui-<n>.png`). A run fails when under 90%
  of the UI frames expected were presented (a hidden session), over
  0.1% of the frames dropped, UI p99 is over 1.5× the refresh period,
  |A/V| p95 reaches 20 ms on the sync clip, or HEVC decodes in software
  where doctor says VA-API decodes it; without a session it skips, and
  with the session locked (logind's `LockedHint`) it fails at once
  and the report says so. Its "UI while decode falls behind" section
  is `gui_decode_behind`'s (D40), which judges what `gui_smoke` can't,
  as that fails any run that drops frames: run 0 holds decode to a
  frame in 50 ms (`--smoke-decode-floor-ms 50`) on a 30 fps seam clip,
  run 1 plays the noisy 5.7K 10-bit clip on VA-API with its frames
  copied (`--smoke-decoder vaapi`, `SPHERECUT_ZERO_COPY=0`), and run 2,
  the control, is run 0 with the UI waiting for each decoded frame
  (`--smoke-control-ui-waits`). With decode behind (at most 85% of the
  frames expected shown), runs 0 and 1 must hold the UI's gates above
  (90% presented, a p99 of at most 1.5 refresh periods) with no
  blocking call on the UI thread, and the control must block and fail
  them; run 1 keeping up is inconclusive, not a failure. Run 1 drains
  VCN before each download under the default `SPHERECUT_VAAPI_DRAIN`
  (`download`, D79), and failed on odin without it. For each run the
  report gives the drain's mode, its `drain` stage and block unless it
  is off, and the probe's slow jobs when `SPHERECUT_GATE_PROBE` is set;
  no gate checks the drain itself. Its runs are listed in
  `gui-decode-behind.json` and its screenshots copied beside the report
  as `<report>-behind-<n>.png`. The
  playback benchmarks (`crates/playback/tests/tier2_playback.rs`) play
  the perf clips and the X5's samples through a `Player` on the GPU at
  60 Hz deadlines into an offscreen 1920×1080 target, unthrottled and in
  real time, and gate 5.7K real time on the hardware decoder `Auto`
  picks (D34). A benchmark records its lines through `testkit::bench`
  (the median of `SPHERECUT_BENCH_RUNS` measured runs, 3 by default):
  into the file hw-test names in `SPHERECUT_BENCH_OUT`, which it puts
  in the report's benchmark table, and to stderr elsewhere.
  `cargo xtask hw-test --list` lists the Tier 2 tests.

### Golden images

`crates/render/tests/goldens.rs` holds the renderer to pictures known to
be right (DECISIONS D32). One test, `goldens`, runs each row of the M1
plan's table (section 6) and the M2 plan's four rows (its sections 7.2
and 7.4, equirect output and motion blur) on lavapipe, from synth's
in-memory planes:

* ten views of synth's grid are **stored** as PNGs in
  `crates/render/tests/goldens/` (the M1 plan's six, and since M2.3
  `equirect_identity`, `equirect_yaw90`, `equirect_roll30` and
  `blur_pan`), and must come out pixel for pixel the
  same at the Mesa build they were blessed on, and on another within
  PSNR 48 dB and SSIM 0.995, with at most 4 pixels more than 4 LSB off
  and none more than 8, which catches the local faults the averages
  miss (implicit LOD round a pole or along a minified line, a black pole
  quad);
* views are held to **the f64 CPU reference** at a PSNR floor set when
  blessing, and minified ones to **the supersampled pattern itself**
  (`synth::render_view_ideal`), with a margin over a level-0 render;
* **the seam and the poles** are placed inside a 2×2 pixel quad and
  compared with a roll twin (the texture rolled by half its width, the
  view turned 180°), pixel for pixel;
* the other rows check one property each: shimmer as the view turns, a
  10-bit ramp, plane layouts and strides, flat fields through the f16
  target, ranges, matrices, chroma siting, an sv3d crop and the LOD heat
  map.

Every row has a negative control, asserted on every run (implicit
derivatives must show the seam, level 0 must shimmer, a swapped range,
matrix or siting must miss), so a check that stops seeing what it checks
fails. The colour rows also have truths that don't go through render's
colour code, which the CPU reference shares: the BT.601 and BT.709
codings of one picture must render alike, and smooth chroma at 4:2:0
must match the same chroma at 4:4:4. `goldens/manifest.json` records,
for every row, the driver build and wgpu version, the commit and date,
every source it renders and the hash of its planes, every view, the
thresholds and every measured number. A source whose planes hash
otherwise than blessed is reported as "the synthetic source changed",
never compared as a render.

Since M3.7 the same binary holds the stitch (D66): a lens pair's rows,
`dfish_seam`'s 8 and `dfish_views`' 9 (the M3 plan's 10.5), each with
its controls and blessed into a directory of its own
(`goldens/dfish_seam/`, `goldens/dfish_views/`) with its own manifest,
and rung 2, the shader's stitch of rung 1's pairs held to rung 1's
pictures, with floors alone in `goldens/rung2.json`. A pair row's entry
records `pictures_fnv64`, a hash of every picture and GPU strip it drew,
which a run from the same source on the driver build that blessed it
must match; other drivers are held by the thresholds alone. The older
rows' PNGs and manifest are unchanged.

To bless, after a change meant to move the pictures, or a Mesa update:

```sh
SPHERECUT_UPDATE_GOLDENS=1 cargo test -p spherecut-render --test goldens
```

It writes the PNGs and the manifest only when every row passes and
every control fails as it should; otherwise it lists what failed and
writes nothing. It prints every calibrated floor as old → new, and
refuses one that would drop by more than 0.5 dB: a render that got
worse, or another driver build. When the drop is meant, as it may be
after a Mesa update, bless with `SPHERECUT_UPDATE_GOLDENS=lower`. Look
at the changed images and the manifest's numbers before committing
them. A failing run writes `<row>-<what>-{got,want,diff}.png` to
`golden-diffs/` in the cargo target directory (`target/golden-diffs/`,
or under `CARGO_TARGET_DIR`).

On a real machine, the Tier 2 `goldens_on_gpu_match_reference` runs the
rows on each GPU against the references and controls only, never
against the lavapipe PNGs, and `goldens_on_host_llvmpipe` runs the
stored set on the machine's own llvmpipe by the other-driver rule; both
note their numbers for the hw-test report, a GPU's CPU checks held to
lavapipe's blessed floors with their error broken down by LOD band.
When the mip pass left its 8-bit means to the driver, RADV's export,
which packs each to f16 toward zero first, cost the RX 7600's wide,
minified views up to 15 dB against the CPU reference; emulated on the
CPU, it reproduces those numbers. With the means rounded in the
shader the RX 7600 comes out at the emulation's own numbers, 58.88 to
60.75 dB, 8.57 dB or more above lavapipe's floors (odin at 918d031,
D32).

A second, smaller set, the **pipeline goldens**
(`pipeline_goldens` in `crates/cli/tests/frame.rs`, PNGs and manifest
in `crates/cli/tests/goldens/`), goes from a real lossless file through
the whole of `spherecut frame`, decoding included, under the same rules,
blessing gate and manifest fields, with `frame --reference` as the CPU
check and FNV-64 of the first decoded frame's planes as the source hash:
10-bit HEVC as `yuv420p10le`, full-range H.264, NV12 against `yuv420p`,
4:2:2 10-bit at full chroma resolution, and the swscale cross-check of
4:4:4 at BT.601 and BT.709, both ranges, 8 and 10 bits (D32). Bless it
with `SPHERECUT_UPDATE_GOLDENS=1 cargo test -p spherecut-cli --test
frame pipeline_goldens`.

### The stitching round trip *(M3, D65)*

Stitching is held to a ladder (the M3 plan's section 4.2): one scene,
one rig and one set of thresholds, each rung compared with the one
below and with the analytic ideal. Rung 0 is sphere's, on points
(M3.3). **Rung 1** and the **attribution matrix** are
`crates/render/tests/instrument.rs` (M3.4):

* synth renders each lens's picture through a camera whose truth it
  knows (`synth::lens`): `SeamLines` and `Grid`, each infinitely far
  and on a sphere of 1.5 m, through the X5-like rig at 768² a lens, and
  `SeamLines` infinitely far through a Kannala–Brandt twin. That is
  five scenes;
* each pair is made ready once (`LensPair`) and
  `reference::render_rig_of` stitches it, and the result is held to
  `synth::render_view_ideal` under `seam`'s masks: more than 12° from
  the seam and for each lens alone, by floors blessed into
  `tests/goldens/instrument.json` under the goldens' rules, a lens
  alone's SSIM over the windows that lie whole inside its coverage; in
  the band, on a view of each side seam and each pole, at most 1 dB
  under the better lens alone; and across the seam, on `SeamLines`'
  three pairs and on neither of `Grid`'s, by the signature (the strips
  within 0.1 px of each other, every term under 0.03°, and on
  `SeamLines` infinitely far under 1 LSB of exposure step once
  matched). A pixel here is the strip's own, 3.81 a degree both ways;
* each control of the plan is planted and must fail, through
  `testkit::control::must_fail`. The band rule's is lens 1 turned 0.5°
  on every view: yawed, and on `Grid`'s poles rolled, where a yaw turns
  the graticule about its own pole. The band rule holds a stitch to the
  better of its own two lenses, so it sees an error that one lens has
  and none that both share: both lenses turned alike pass it and every
  seam check, and must fail the ideal;
* for 24 planted errors, the shift each bin should show is predicted
  with no images (`tests/common/predict.rs`), the strips must give it
  within 0.05 px rms, and the signature must put it on the term the
  prediction names, with a term the geometry couples to it at the
  predicted ratio (depth names d1 with a0 on this rig, whose lens
  centres lie 4.3 mm apart in the seam's plane). The same fields are
  held to the M3 plan's error budget (3.4), by the source's two scales.

Bless with `SPHERECUT_UPDATE_GOLDENS=1 cargo test -p spherecut-render
--test instrument`: the manifest is written only when all of the
binary's tests pass and every control fails. The binary is bound by
the CPU, at about 41 CPU-seconds: 10.5 s of its 11 s on four free
cores, and twice and four times that on two cores and on one (D65).
The round trip proves the instrument consistent with synth's camera
and nothing about a real one; the later rungs (the shader in M3.7, a
lossless file in M3.5, exports, the viewer, and Pat's footage) take it
from there. Rung 2 is these planes through the shader: since M3.7 the
goldens binary's `tests/dfish/rung2.rs` draws rung 1's shots through
`StillRenderer` from rung 1's pairs and holds them to rung 1's pictures
by D32's reference rule, with floors in `goldens/rung2.json`, and
agent's `rung3_gpu_render_equals_rung2` holds the rung 3 file through
`Still::open_pair` on the GPU to rung 2's render byte for byte. Rung 1's
camera, far tune, frames and views are `synth::rung`'s (M3.5), and the
boundary and `sphere_rig` are in the boundary crate (M3.5, F137):
rung 3 and M3.7's rung 2 reach both, so every rung's camera is rung
1's. `Scene`, `Masks`, the stitches, the ideals and the scores, with
the camera's near scene and its rigs and the Kannala–Brandt camera,
are in render's `tests/common/rung1.rs`, and the attribution (`Plant`,
`Lands`, `attribute_to`, `apart_deg`) in `tests/common/attribution.rs`:
M3.7 lifted them from `tests/instrument.rs` for rung 2 to share, moved
and not copied, and `tests/instrument.rs` holds them to rung 1's floors,
its band rule and the matrix. Each test binary that takes them renders
its own pairs, since `RenderCache::shared()` is one process's.
