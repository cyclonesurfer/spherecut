# The CLI's JSON contract

What `spherecut probe --json`, `spherecut doctor --json`, `spherecut
frame --json` and `spherecut render --json` print, for scripts and AI
agents. A1's MCP tools return the same time shapes and codes. DECISIONS
D27 records why it is this way, and D51 how `render` extends it.

## One document per run

With `--json`:

- **stdout** carries exactly one JSON document per run, on success and
  on failure: one line of compact JSON, ending in a newline. Newlines
  inside strings are escaped, so the document is always one line.
  `render` writes lines before it, its start and its progress, each a
  whole envelope of its own (below); the document is the last line.
- **stderr** is for people: the log (see `SPHERECUT_LOG` in the README)
  and an `error:` line for each failure. Its wording changes; never
  parse it.
- **The exit status** says how the run ended (below), and so do the
  document's `ok` and `error`.
- `--help` and `--version` print text, with `--json` too, and exit 0.
- When the reader of stdout goes away (`spherecut probe --json *.mp4 |
  head -c 0`), the document isn't written and the exit status is the
  same as it would have been. When stdout can't be written at all (a
  full disk), stderr says so and the run exits 1. frame writes its
  document after the PNG is in place, so then the PNG is there despite
  the exit 1.
- A panic, a bug in Spherecut on any thread, is still one document: an
  `internal` error that says where it panicked, with exit 1. Rust's own
  report of it goes to stderr.
- If stdout holds no document at all, the run was killed by a signal
  before it wrote one; a shell shows 128 + the signal's number as `$?`.
  Treat that as a failed run. A kill on purpose, such as SIGINT (Ctrl+C)
  or SIGTERM (130 or 143), is no bug: probe and doctor don't catch them,
  and `frame` catches only the first Ctrl+C, which ends it with a
  `cancelled` document and exit 4 (below); a second Ctrl+C kills it.
  Anything else is a crash, such as SIGSEGV or SIGABRT inside FFmpeg (139
  or 134): please report it.

## Versions

`schema` names the document and its version: `spherecut.probe/1`,
`spherecut.doctor/1`, `spherecut.frame/1`, `spherecut.render/1`,
`spherecut.call/1`, and `spherecut/1` for a usage error that names no
subcommand. Check the whole string.

Within a version:

- fields are only added, never removed, renamed or given another type;
- a code keeps its name and meaning;
- new codes, and new values of fields that list choices (such as a
  stream's `kind` or a camera's `layout`), may appear.

So a reader ignores fields it doesn't know, and handles a code it
doesn't know by the exit status. Anything else is a new version, such as
`spherecut.probe/2`. The order of keys in an object means nothing.

## The envelope

```json
{"schema":"spherecut.probe/1","ok":true,"result":{...},"warnings":[]}
```

| Field | Type | What |
|---|---|---|
| `schema` | string | The document's name and version |
| `ok` | bool | Whether the run did what was asked: true exactly when there is no `error` |
| `result` | object, or absent | The command's result (below). Absent for a `usage` or `internal` error. probe and doctor have one in every other run, failed or not: a damaged file still has its report, and doctor's errors come with doctor's report. `frame` has one exactly when it wrote the frame: a failed `frame` run has none |
| `error` | error, or absent | Why the run failed. Absent when `ok` is true |
| `warnings` | array of warnings | About the run as a whole. probe and doctor report what they find in `result`, so for them this is always empty in version 1. `frame`'s are about its file and its devices, and a failed run keeps the ones it gave before it failed |

An **error** is:

| Field | Type | What |
|---|---|---|
| `code` | string | Stable, snake_case (see Codes) |
| `message` | string | For people; the wording may change |
| `path` | string, or absent | The file it is about |
| `ffmpeg_log` | array of strings, or absent | FFmpeg's warnings and errors about a file it could not open, which often say why (`moov atom not found`). Absent when empty |

A **warning**, and each of probe's problems, is `{"code", "message"}`,
both strings.

Paths are text: bytes of a file name that aren't UTF-8 show as U+FFFD,
as in the text output.

## Times and rationals

Time in Spherecut is exact, and so is its JSON.

- A **rational** (a frame rate, a time base, a sample aspect ratio) is a
  string: `"n/d"`, reduced, with `d` > 1, or `"n"` when it is an integer.
  `n` may be negative. 29.97 fps is `"30000/1001"`, 25 fps is `"25"`, a
  time base is `"1/90000"`.
- A **time** is an object:

  ```json
  {"exact": "7007/30000", "seconds": 0.23356666666666667}
  ```

  `exact` is the time in seconds as a rational, and is the time.
  `seconds` is the same value as a float, for display and rough sums;
  never use it to tell frames apart.
- A **frame time** is a time that is a frame of a video stream, in clip
  time (below). It adds `frame`, the frame's index from the stream's
  first presented frame (0), when the index is known: for a
  constant-frame-rate stream, or a frame reached by counting from the
  start. A variable-frame-rate stream's frames are addressed by time
  alone, so `frame` may be absent, and a reader must allow for that; a
  frame time without it is a plain time:

  ```json
  {"exact": "1001/10000", "seconds": 0.1001, "frame": 3}
  {"exact": "1001/10000", "seconds": 0.1001}
  ```

  probe and doctor have none. `frame` gives one for the frame it
  rendered (`result.frame.time`), and A1's tools give them wherever a
  time is a frame.

Two timelines, which differ for many files:

- **The container's**, in probe: a container's `start_time` and a
  stream's `start_pts` are FFmpeg's timestamps as the file has them, and
  `start_time` may be far from 0 (a file made with `ffmpeg
  -output_ts_offset 10` has one near 10 s, and its video stream's
  `start_pts` is 128000 at `time_base` `"1/12800"`). `duration`s are
  lengths, not positions.
- **Clip time**, in `frame` and A1's tools: 0 is the stream's first
  presented frame, whatever the container's `start_time`, edit list or
  B-frame delay (M1 plan, section 3.3). `--time 0.5` is half a second
  into the clip, so the first frame of the file above is `frame --time
  0`, not `--time 10`. A frame time is in clip time: frame n of a
  constant-rate stream is at n / `avg_frame_rate`.

To read `exact`: split at `/` and parse both parts as 64-bit integers
(`-?[0-9]+` and `[0-9]+`), never as floats. Spherecut reads its own
output back to the same value; `spherecut_core::Rational` does it with
`str::parse`, and `Time` and `FrameTime` deserialize from these objects,
ignoring `seconds`. A `FrameTime` without `frame`, or with `"frame":
null`, has `frame: None`; Spherecut leaves the field out rather than
writing null.

Integer timestamps stay integers: a stream's `start_pts` is in ticks of
its `time_base`.

## Exit statuses

| Status | Meaning | probe | doctor | frame | render |
|---:|---|---|---|---|---|
| 0 | The run did what was asked | Every file is ok (warnings don't count) | No problem of severity error; with `--file`, the file probes too, whether or not it can be stitched | The PNG is written (warnings don't count) | The MP4 is written and passed its checks (warnings don't count) |
| 1 | An input or a check failed, or Spherecut itself did (`internal`) | At least one file failed | At least one problem is an error: no H.264, HEVC, ProRes or AAC decoder, or nothing that decodes AV1 (D18); or, with `--file`, the file can't be probed (probe's code for it, in place of `doctor_errors`) | No frame: the output is in the way, the file is missing, damaged before the frame or not an equirect, the frame is past the end, the GPU failed, ... (Codes) | No file: the output is in the way, the project doesn't load or its clip is offline, `--range` is outside the sequence, a stage of the export or a check of the file failed, the disk hasn't room, ... (Codes) |
| 2 | Usage error: the command line doesn't parse | yes | yes | Also a value clap can't check alone: a `--fov` past the projection's limit, a `--size` past the GPU's, a `--stream` that isn't a video stream, `--reference` with `--filter aniso`, `--zero-copy` with `--decoder software`; `--fov` or `--morph-to` (and so `--morph`) with `--projection equirect`, and `--morph-to equirect` on any projection; and, once probe has seen the file, `--lens`, `--seam`, `--geometry` or `--stitch-distance` on a file that isn't a camera's pair | An unknown preset, codec or choice, or a `--range` that doesn't parse |
| 3 | A codec or device the command itself needs is missing | never | never | `no_gpu`, `adapter_not_found`, `no_decoder`, `hw_unavailable`, `hw_unsupported` or `hw_failed` when `--decoder vaapi` or `vulkan` named the hardware (on a camera's pair as on any file, since M3.7, with or without `--reference`), and `import_failed` with `--zero-copy` | `no_gpu`, `adapter_not_found`, `no_encoder` (no encoder for the codec that the run can use), and `hw_unavailable`, `hw_unsupported` or `hw_failed` when the hardware failed to open or in its first second and either `--encoder vaapi` named it or, with `auto`, there was no other encoder to go on in (VA-API the only one for the codec, as for H.264 with stock Fedora's ffmpeg-free, which has no libx264) |
| 4 | Interrupted (SIGINT), leaving no output file; the document's code is `cancelled` | never | never | The first Ctrl+C | The first Ctrl+C |

The GUI (`spherecut` with no command) exits 3 too: without a display
(`no_display`), without a GPU (`no_gpu`), or when no adapter matches
`--adapter` (`adapter_not_found`). It prints no document, only the
message on stderr. A missing decoder is a warning in probe and a finding in doctor,
so neither exits 3: doctor checks capability and reports it. frame's
`--decoder auto` never exits 3 for the hardware: it decodes in software
instead, and says why in `result.decode.fallback`.

## Codes

Every code the contract defines. A file's code fails the run with
`files_failed` and exit 1.

The run's `error.code`:

| Code | Exit | Meaning |
|---|---:|---|
| `usage` | 2 | The command line doesn't parse, or frame's own check of the flags fails (the exit table's status 2); the message is clap's, or names the flag, with the usage line. frame's checks made once probe has seen the file (a pair's flag on a file that isn't a pair) name the flag and the file, with no usage line |
| `files_failed` | 1 | probe: at least one file failed; each file's `error` says why. The message names the first |
| `doctor_errors` | 1 | doctor: at least one problem is of severity error; the message lists them, and `result.issues` has them in full |
| `internal` | 1 | A failure of Spherecut's own, such as a panic or a document that can't be made; the message says where, and there is no `result`. Please report it |
| `output_exists` | 1 | frame: something is at the output (a file, or a link, even a dangling one) and `--overwrite` wasn't given; or something appeared there while the frame was rendered, which is left alone |
| `not_equirect` | 1 | frame: the file isn't tagged as a stitched equirect (dual fisheye, a cubemap, an LRV proxy, a 2:1 picture without spherical metadata); the message says what it is. `--equirect` renders it as one anyway. A camera's pair of lenses (an Insta360 file) is stitched, on the GPU or under `--reference` on the CPU (M3.7); a pair that can't be stitched (no calibration, a trailer, record or calibration string that can't be read, a camera the table says isn't stitchable, a rig that can't be built) is `not_equirect`, the message naming the part at fault and saying that `--lens 0|1` shows each lens as coded; all but the rig are refused before the GPU is opened, so on a host with no GPU too |
| `out_of_range` | 1 | frame: no frame at the time or number asked for: it is past the end, or so far past it that the stream's timestamps can't hold it. The message gives the clip's range, or its frame count |
| `cancelled` | 4 | frame: interrupted by the first Ctrl+C (SIGINT); no output file is written, and the temporary file is removed |
| `no_imu` | 1 | frame `--stabilize lock`, `follow` or `free`: the file has no IMU Spherecut can use, so the frame can't be stabilised: "--stabilize: {file} can't be stabilised: {why}", why being that the file isn't a camera's (no Insta360 trailer), no IMU in the file, a camera whose IMU was never measured, an IMU that couldn't be read (the camera's words), an IMU that couldn't be analysed, or a frame rate FFmpeg can't give; and, in its own words, a file that isn't a camera's pair once probe has seen it: "--stabilize: {file} isn't a camera's pair of lenses (an Insta360 dual fisheye file), the only file Spherecut stabilises" (M4.8) |

A file's `error.code` in probe (`result.files[].error.code`):

| Code | Has a report | Meaning |
|---|---|---|
| `not_found` | no | No such file, including a path that looks like a URL (`http://host/x.mp4` is a path) |
| `io_error` | no | Another error reading it, such as permission denied, a read error from a failing disk or card, or a path through a regular file. Never `damaged`: the file may be fine |
| `not_a_file` | no | A directory, pipe, device or socket |
| `not_media` | no | Empty, or FFmpeg doesn't know it as media |
| `unsupported_container` | no | FFmpeg reads it as a container Spherecut doesn't open (an HLS playlist, an ffconcat script, WAV, ...); the message names it (D24) |
| `nested_open_refused` | no | Opening it, FFmpeg tried to open another file or URL, which is refused (D24). A guard: with only the MP4/MOV and Matroska demuxers allowed, and MP4's references to other files off, no file is known to cause it |
| `truncated` | yes or no | It was cut short: a top-level MP4 box or the Matroska Segment runs past the end of the file, or the file ends before its Matroska Segment starts. Without a report when FFmpeg can't open what is left |
| `damaged` | yes or no | Its structure is damaged in another way (README, "Build and run", lists what probe checks). Without a report when FFmpeg can't open it |
| `no_video_or_audio` | yes | It holds only subtitles, data or attachments |
| `open_failed` | no | FFmpeg could not open it for a reason probe can't name more closely, such as a Matroska file damaged inside (probe checks only a Matroska file's length); `ffmpeg_log` often says why |

A report's `damage[].code`: each piece of damage is `truncated` or
`damaged`, as above; a file with any `truncated` damage fails as
`truncated`.

| Code | Meaning |
|---|---|
| `truncated` | The cut itself: the box or Segment that runs past the end |
| `damaged` | Anything else probe finds wrong with the structure |

A report's `warnings[].code`, which don't fail the file:

| Code | Meaning |
|---|---|
| `too_large` | A stream's pictures are larger than the 2^27 pixels (16384×8192) Spherecut decodes (D24); the message gives the size |
| `no_decoder` | This FFmpeg has no decoder for a stream's codec |
| `cannot_decode` | FFmpeg could not set a stream up (an unknown sample entry, an empty track), or its decoder lacks a feature the stream uses |
| `unexpected_first_box` | FFmpeg reads the file as MP4/MOV although its first box is of a type such files don't start with |
| `track_without_stream` | An MP4 `trak` that FFmpeg gives no stream |
| `bad_trailer` | An Insta360 trailer, or a record or calibration string in it, that can't be read; the message says which and why. What it would have given is null, and the file plays without it. A file that ends in an `inst` box, where the X5 puts its trailer, but not in the trailer's magic gets one too, naming the first byte that differs |

frame's `error.code` is also one of probe's file codes above, for the
file it opens (`not_found`, `not_media`, `truncated`, ... with `path`
and, when FFmpeg couldn't open the file, `ffmpeg_log`), with exit 1;
`not_a_file` and `io_error` are about the output as well (a directory or
device at `-o`, a name ending in `/` or `/.`, a directory that doesn't
exist). A seek that damage stops short of the frame fails with the
damage's cause: `truncated` (the file is cut short before it, which
for Matroska includes a file shorter than its Segment says),
`damaged` (corrupt data), or `io_error` (a read error); the message
names the last good frame's time. `--frame N` on a variable-rate
stream, which counts frames from the first, fails the same way when
damage stops the count. On a constant-rate stream `--frame N` is the
frame shown at N's time, and when that is another frame, the frames
are missing there: `damaged` ("has no frame N: at its constant rate
frame M is shown in its place"), or `out_of_range` when it is the
last frame. A cut inside the first frame's own data is
`decode_failed`, since no frame decodes at all.

doctor `--file`'s `error.code`, when the file can't be probed, is one of
probe's file codes above, for that file, with exit 1.

Errors of the decoders, which probe and doctor don't give as the run's
error, and which frame does (exit 1 unless the table says 3); doctor
`--file` gives them as a lens's `error`:

| Code | Meaning |
|---|---|
| `decode_failed` | A decoder failed, or the file has no video stream (frame; doctor `--file` checks such a file, with `a video stream` missing) |
| `no_decoder` | This FFmpeg has no decoder for the stream's codec; the message names it, by its four-character code when FFmpeg has no name for it (exit 3) |
| `too_large` | As the warning above, as an error: the decoder refuses the stream |
| `hw_unsupported` | The hardware decoder refuses the stream; software may still decode it (exit 3 when `--decoder vaapi` or `vulkan` named it) |
| `hw_failed` | Decoding or downloading a frame on the hardware device failed: the device's failure, not damage in the file (D30); software may still decode it (exit 3 when `--decoder` named it) |
| `hw_unavailable` | The hardware device can't be opened, such as no render node or a Vulkan device that can't decode (exit 3 when `--decoder` named it) |
| `unsupported_pixel_format` | The decoder's pixel format is neither one Spherecut uploads as it is nor one swscale converts; the message names it |
| `not_implemented` | A part of the decoding backend that isn't built yet; the message names it. No shipped path returns it (as of 2026-11-14) |
| `no_stream` | The file has no stream of the kind playback asked for, such as audio (not yet given by a CLI command) |

With `--decoder auto`, the `hw_*` codes never fail the run: they are the
`code` of `result.decode.fallback`.

Errors of the GPU, which frame gives:

| Code | Exit | Meaning |
|---|---:|---|
| `no_gpu` | 3 | Vulkan lists no adapter at all: no driver, or no loader. The message names `spherecut doctor`, which gives the command that installs them |
| `adapter_not_found` | 3 | No adapter matches `--adapter` (or `SPHERECUT_ADAPTER`); the message lists those there are |
| `gpu_failed` | 1 | The adapter gave no device, the device refused work or was lost, or reading the picture back failed |
| `out_of_gpu_memory` | 1 | The GPU ran out of memory |
| `import_failed` | 3 | `--zero-copy`: the frame can't reach the GPU without a copy through the CPU: the device has no DMA-BUF import, its driver refuses the picture's format, modifier or size, or the decoder didn't export it (it decoded in software, or VA-API refused); with `--decoder vulkan`, the device can't be shared with FFmpeg's Vulkan Video (no decode queue, as on lavapipe), FFmpeg won't decode on it, or the decoder didn't leave the frame there; the message says which. Without `--zero-copy` the frame is copied instead |
| `invalid_input` | 1 | A picture the renderer can't use, such as a plane that doesn't match its layout; and for `frame --project` and `render`, a cap's patch PNG that won't load (not a whole PNG, over 16 MiB or 4096 pixels a side, or changed while it was read), `path` the patch's, quoting nothing of the file, before any frame (M3.20) |
| `too_large` | 1 | The source picture is larger than the GPU's textures (a `--size` past them is a `usage` error) |
| `internal` | 1 | As above |

frame's `warnings[].code`, which don't fail the run:

| Code | Meaning |
|---|---|
| `stereo_left_eye` | A stereo source (Spherical Video V2 top-bottom or left-right): its left eye is rendered |
| `stereo_unknown` | A stereo layout frame doesn't know (`stereo_custom`, or a value the specification doesn't define): the whole picture is rendered, as mono |
| `crop_applied` | Spherical Video V2 crop bounds: the picture covers part of the sphere, which the message gives, and the rest is black |
| `pose_not_applied` | A non-zero Spherical Video V2 pose, which M1 doesn't apply (M2 does); the message gives it |
| `anisotropy_unavailable` | `--filter aniso` on a device without anisotropic filtering: the render is isotropic, and `result.filter` is `iso` |
| `bad_trailer` | probe's warning of an Insta360 trailer, record or calibration string that can't be read (above), naming the file: frame carries it on every run of such a file, whether the run renders or fails |
| `geometry_assumed` | A camera's pair whose model has no entry in Spherecut's table of cameras, stitched (on the GPU, or on the CPU with `--reference`) by the X5's entry, provisional: the message names the file and gives the table's notice, `geometry assumed from the X5`, and its evidence, as probe's `geometry` and `stitch.geometry.notice` do |
| `not_stabilized` | Stabilisation was asked for and can't be applied, so the frame is drawn as at `off` and `result.stabilize` is left out. `--stabilize` on a file: "{file} is not stabilised: the frames fall outside the IMU's span ({n} of {N}): Sync it" (`--sync-offset` puts them there, or the file's clock does); a file with no IMU it can use is `no_imu` instead. With `--project`, as render's (below) |

`truncated` and `damaged` (and `io_error`, a read error the decoder
meets) are warnings too, for damage probe finds before the seek and for
damage the decoder meets after the frame: the frame is still exact, so
the run goes on. Damage before the frame fails
the run instead (above).

The GUI's, which it gives only as its exit status and a message on
stderr:

| Code | Exit | Meaning |
|---|---:|---|
| `no_display` | 3 | No display to open a window on: `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` and `DISPLAY` are all unset or empty (winit's own rule). The message names the commands that work without one |
| `timed_out` | 1 | The smoke run (below): no frame of the clip within 60 s of opening it, or no UI pass for 15 s (the window isn't drawn) |

The smoke run's own failures also use `cancelled` (exit 4: the window
closed before the run had ended), `io_error` (its JSON can't be written)
and `internal`, and the player's code when the clip can't be opened or
played (`not_found`, `gpu_failed`, ...).

render's `error.code`, beside `usage`, `internal`, `output_exists`,
`not_a_file`, `io_error`, `out_of_range`, `cancelled`, the GPU's codes
and `decode_failed` as above:

| Code | Exit | Meaning |
|---|---:|---|
| `not_project` | 1 | The project file isn't one: not JSON, or not a Spherecut project |
| `newer_schema` | 1 | The project was saved by a newer Spherecut, whose schema this one doesn't read |
| `malformed_project` | 1 | The project file doesn't read as one: a field of the wrong kind, or a time whose `seconds` and `exact` disagree; the message gives the JSON pointer |
| `invalid_project` | 1 | The project breaks one of its rules, as loaded or with the flags' changes, or its sequence's size isn't a preset (`--preset` gives one) |
| `media_offline` | 1 | A clip's media file isn't where the project says (relinking a moved file is M5's); `path` is where it was looked for. In a sequence of more than one clip (M5.2) the message names the first clip on an unmuted track that uses it ("clip {id} is offline: …"); `render` looks for every such clip's media before any frame, `frame --project` for the media of the clip its frame shows. So too a cap's patch PNG that isn't there, or is no file to read (a folder, or a pipe, which is never waited on), for `frame --project` and `render`, before any frame, `path` the patch's (M3.20) |
| `not_yet` | 1 | The clip's media is a GoPro EAC pair (`eac_pair`; or, refused after `media_offline` on the file's probe, an `equirect` source on a file probe takes for one, `layout` `gopro_eac`): stitched rendering of a GoPro EAC pair arrives in M3.18, and until then nothing is rendered, so no track is ever shown alone as an equirect. `path` is the media file, and the message names no flag of `frame`'s (`--equirect` would show one track alone). Checked before `media_offline`, and `frame --project` refuses it so too, with the same `path` and message. A camera's two fisheye lenses (`dual_fisheye`) render stitched by the project's source since M3.11 |
| `not_equirect` | 1 | The clip's file, probed, is one the export won't render as the project holds it, in the words the window and agents give too (`spherecut_export::source`): an `equirect` source on a file of two or more video streams of one size, but one probe takes for a GoPro EAC pair (`not_yet`), which would show only the first, said by what the file is: a camera's pair that stitches (a schema 1 project, Treat as equirect), the message saying that the window's Stitch it, or `set_source` to the camera's dual-fisheye source, makes it a stitched pair; a camera's pair with no calibration a stitch reads ("… with no calibration: shown as its lenses; … nothing renders it stitched"); a camera the table refuses, in the table's words; or streams of no camera's pair ("… holds 2 video streams of one size, shown side by side as lenses …"), none of these three offering a stitch; or a `dual_fisheye` source of a camera Spherecut's table of cameras won't stitch, in the table's words; or a camera's pair whose lenses the frame lock refuses, naming the field in which they differ ("…'s lenses don't lock (stss) …"), found once the lenses' decoders open, before anything renders. `path` is the media file. Checked after `media_offline`, and `frame --project` refuses it so too |
| `cannot_export` | 1 | The project can't be exported as it is: an empty trim, a trim of more frames than an export holds, PCM ambiX copied into a 360 MP4 (YouTube takes it only in a MOV: ask for `--audio aac`), a camera's pair that ends at or before the trim's start (naming the lens that ends it), or, in a sequence (M5.2), at or before the first frame its clip shows (naming the clip and the lens). The export's own refusal of a source it won't render is this code too: an `equirect` source on a file of two or more video streams of one size, a camera the table of cameras won't stitch, a camera's pair whose lenses the frame lock refuses (naming the field in which they differ) or a GoPro EAC pair; `render` refuses each of these first, before a job starts, as `not_equirect` (`not_yet` for the EAC pair, and for an `equirect` source on a file probe takes for one) in the same words, so `cannot_export` carries them only where the export itself reaches them. A cap patch PNG the export's own thread can't draw is this code too, naming the media, the pole and the path (M3.20); `render` looks at the patch first, as `media_offline`, `media_changed` or `invalid_input` |
| `no_encoder` | 3 | No encoder the run can use for the codec: `--encoder vaapi` without a render node or without the codec's VA-API encoder in this FFmpeg, or no software encoder for it |
| `hw_unavailable`, `hw_unsupported`, `hw_failed` | 3 | `--encoder vaapi`: the device can't be opened, its encoder refused the job (or AV1 at a size VA-API would pad: not a multiple of 64 wide and 16 high; or any codec on an AMD GPU, whose VA-API encoders Spherecut leaves alone unless `SPHERECUT_VAAPI_ENCODE=1`, D81), or it failed on a frame in its first second. With `auto` they are `fallback`'s code instead, and the export goes on in software, unless VA-API is the only encoder for the codec (as for H.264 with stock Fedora's ffmpeg-free, which has no libx264): then they fail the run with exit 3 as with `vaapi` |
| `no_space` | 1 | The output's folder has less free space than two copies of the export at its preset's highest bitrate need (both are on the disk while the file is finished); the message gives both numbers, and `path` is the folder |
| `decode_failed` | 1 | Opening the clip, or a frame of it, failed (or the decoder concealed damage in it); the message gives the frame's time |
| `lenses_apart` | 1 | A camera's pair whose two lenses' frames weren't at one time where the export joins them; the message gives the pair's number and both times |
| `render_failed` | 1 | The GPU's projection, YUV pass or readback failed for a frame |
| `encode_failed` | 1 | The encoder failed, after its first second (before it, `auto` goes on in software) |
| `mux_failed` | 1 | FFmpeg's MP4 muxer failed |
| `metadata_failed` | 1 | The last pass, which writes the spherical boxes and moves the moov first, failed |
| `check_failed` | 1 | The finished file failed one of the checks made before it is put in place; the message names the check and what it found |
| `io_error` | 1 | The file couldn't be written: the disk filled during the export (after the free-space check passed), the file grew past what the file system takes, or the disk failed or is read-only. `path` is the output. Never an encoder's fault: `auto` doesn't go on in software for it |

A failed stage's message starts with the stage and, where there is one,
the time of the frame involved (`encode at 4.033 s: ...`). A failure
writes nothing at `-o`: the temporary files are removed.

render's `warnings[].code`, which don't fail the run: `stereo_left_eye`,
`stereo_unknown`, `crop_applied` and `pose_not_applied` as frame's, and:

| Code | Meaning |
|---|---|
| `media_changed` | The clip's media file is there but isn't the one the project added (its size or first MiB differs); it is exported anyway. So too a cap's patch PNG that isn't the file its cap was set with: `frame --project` and `render` draw the PNG as it now is (M3.20) |
| `provisional_geometry` | The clip's media is a camera's pair whose stored geometry is provisional, and Spherecut's table of cameras has it settled ("a settled one") or guesses on other evidence ("a different guess": the table keeps no order, so the project's guess may be the later one) (M3 plan 11.4): the message names the file and gives the table's evidence. The project keeps its own geometry until an edit changes it, so its renders don't change by themselves: the pair renders as stored. `frame --project` gives it so too |
| `h264_level_6` | H.264 wider than 4096 pixels needs level 6, which many players' hardware decoders can't play; HEVC or AV1 play more widely |
| `no_audio` | The clip has no audio stream; the export has no audio track |
| `audio_encoded` | `--audio copy`, and the audio is encoded again as AAC: its codec or timing can't be copied exactly, the export is flat and the audio ambiX (encoded as stereo), or (M4.9, D111) the export is 360, the audio ambiX and the picture turns, by an orientation other than the identity or by the media's stabilisation: "the ambiX audio is encoded again to turn it with the picture", the field turned with it by `O⁻¹ · S` |
| `ambix_not_turned` | Never given since M4.9, which turns the ambiX field with the picture (`audio_encoded`, D111); kept so the code keeps its meaning (D27): a 360 export turned from the source by its orientation whose ambiX sound field wasn't turned with it |
| `audio_ends_early` | The clip's audio ends before the export does: silence after, or a shorter copy. In a sequence's mix (M5.2) the message names the clip: "clip {id}'s audio ends {t} s into the export: silence after" |
| `audio_mixed` | `--audio copy` (or the sequence's own choice of copy) for a sequence that isn't one clip at its start (M5.2, D122): a copy can't join clips, so the audio is mixed and encoded as AAC at 48 kHz |
| `stereo_mix` | A 360 export of a sequence whose heard clips are some ambiX and some not (M5.2, D122): the mix is stereo, an ambiX clip's sound mixed down to stereo as a flat export's is; the message names a clip that isn't ambiX |
| `free_space_unknown` | The output's folder can't say how much room it has, so it wasn't checked |
| `lens_short` | The clip's media is a camera's pair one of whose lenses has fewer frames than the other: the export ends at the shorter lens's last frame, where the player ends the pair, and the message is the viewer's words for it, the lens named as the window names it ("Lens A, track 1 has 1 fewer frame than the other lens") |
| `saved_range_unused` | Without `--range`, the sequence's saved In and Out are stored but not taken (the M5.9 review's second finding): the project is one clip at the sequence's start, which takes its trim ("the project is one clip at the sequence's start, which takes its trim: the sequence's saved In and Out are kept for when it has more clips"), or the saved In is at or past the sequence's end, which marks nothing, so all of it is rendered ("the sequence's saved In at {t} s is at or past its end at {t} s, so it marks nothing: all of the sequence is taken"). Agents' `render`, `compare` and `look` give it so too |
| `not_stabilized` | The clip's media asks for stabilisation (its `stabilize` mode isn't `off`) and it can't be applied, so the frames are rendered as at Off and `result.stabilize` is left out: "media {id} is not stabilised: {why}", why being "no IMU in the file", "the camera's IMU was never measured (…)", "the frames fall outside the IMU's span ({n} of {N}): Sync it" (any frame of the file, not only the range exported) "the IMU couldn't be read: {the camera's words}", "the IMU couldn't be analysed: {why}" or "the file isn't a camera's: it has no Insta360 trailer". `frame --project` and agents' renders of a project give it so too (M4.8) |

A hardware encoder or decode the export didn't take is not a warning:
it is `fallback` and `decode.fallback` in the result, and the progress
lines, as frame's decode is.

`crates/cli/tests/contract.rs` lists every code, so a rename fails a
test.

## `spherecut probe --json <FILE>...`

`result` is always `{"files": [...]}`, one entry per file in the order
given, for one file as for many. The run is ok when every file is.

A file entry:

| Field | Type | What |
|---|---|---|
| `path` | string | The path as given |
| `ok` | bool | Whether the file passes: true exactly when there is no `error` |
| `report` | report, or absent | What probe found, whenever FFmpeg could open the file |
| `error` | error, or absent | Why the file fails. A damaged file has both `report` and `error`. `error.ffmpeg_log` is there only without a report; with one, FFmpeg's log is the report's `ffmpeg_log` |

A report:

| Field | Type | What |
|---|---|---|
| `path` | string | The path as given |
| `file_size` | integer | Bytes |
| `container` | object | `format` (FFmpeg's demuxer name, such as `mov,mp4,m4a,3gp,3g2,mj2`), `format_long` (its description), `duration` and `start_time` (times, or null), `bit_rate` (bits per second, or null), `tags` (an object of strings) |
| `streams` | array | One per FFmpeg stream, below |
| `mp4` | object, or null | For MP4/MOV files: `brand` (string or null), `top_level` (the first 64 top-level boxes, as `[type, size]` pairs in file order), `top_level_omitted` (how many more there are; a fragmented recording has thousands), `trailing_bytes` (after the last whole box, where some cameras put vendor data), `truncated` (the top-level box cut off by the end of the file: `fourcc` (string or null), `offset`, `header_len`, `size` (or null), `present`; or null), `warnings` (the box reader's own, as strings; each is also in `damage`) |
| `camera` | object, or null | `vendor`, `model`, `firmware`, `serial` (strings or null; an Insta360 file's model, firmware and serial are its trailer's), `layout` (one of `equirect_tagged`, `equirect_likely`, `insta360_dual_fisheye`, `go_pro_eac`, `dji_dual_fisheye`, `low_res_companion`, `unknown`), `evidence` (strings) |
| `lenses` | object, or null | An Insta360 dual-fisheye master's two lens streams: `tracks` (their FFmpeg indices, in file order); `binding`, which track each calibration block describes, as Spherecut's table of cameras has it for the file's model and firmware (`direct`: block b, track b; `reversed`: block b, track 1 − b, the X5's); `evidence` (how the table knows: for the X5, the evidence of the entry M3.6's fit on clips 8 and 10 left, as `rig-fit --known-row` printed it: a sentence for people with no counts in it, of the scenes, what each of 8.6's rules settled or found, the questions left open, the status and the note's path, `On stand-in clips, a wall and a turn: the lenses stitch; the lens order is indistinguishable at the seam; the V6 reading, the lens angles, V3 or V6, the translation and up and down are open. Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md`); and `screen_side` (the FFmpeg index of the lens on the screen's side, once a take settles it; null until then). `binding` and `evidence` are null when the trailer has no calibration a stitch reads (see `geometry`). Null for any other file, an LRV among them, whose one picture holds both lenses |
| `calibration` | object, or null | The calibration an Insta360 file's trailer holds, when a string of it parses: `generations` (those whose working string parses, oldest first, of `v1`, `v2`, `v3` and `v6`), `in_use` (the one the camera says it uses, when its string parses: `v6` on the X5; or null), `canvas` (`[width, height]` of the side-by-side picture the strings are in: the one in use's, else the newest's), `window` (the part of each lens's square the tracks show: `src` (the square on the canvas), `dst` (the track's) and `offset`, each a pair; or null), `hash` (16 hex digits: FNV-1a 64 over the working strings of `v1`, `v2`, `v3` and `v6` in that order, each followed by a NUL byte, a missing one by the NUL alone; a project's snapshot of the calibration records the same hash, M3 plan 11.1) |
| `geometry` | object, or null | How sure the lenses' geometry is, from the entry for the file's camera in Spherecut's table of cameras (M3 plan 5.3): `status` (`provisional`, `settled`, `fitted` or `user`), `evidence` (a sentence from the table, never the file's text: for the X5 the one `lenses.evidence` gives above, which names the fit's note in the repository; on firmware the entry wasn't measured on, or a model with no entry, which gets the X5's, it is provisional and says so) and `notice` (what a user is told of the entry, as the table words it: `geometry assumed from the X5` for a model with no entry of its own, null otherwise; the text gives it after the evidence, in brackets). On an Insta360 master and its LRV, which holds the master's strings. Null when the trailer holds no V3 or V6 calibration that a stitch reads: none; a V3 or V6 string that doesn't parse (a `bad_trailer` warning says which); field 136 missing, or naming none of them, or one the trailer doesn't hold (`calibration.in_use` null); or what a stitch can't hold, such as a window that isn't square or field 136 naming V1 or V2 (a `bad_trailer` warning, `the Insta360 trailer's calibration can't be stitched: ...`, says why) |
| `companion` | object, or null | The recording's other file, by its name, when it is there: an Insta360 master's LRV (`LRV_…_01_NNN.lrv` beside `VID_…_00_NNN.insv`) or an LRV's master. `path` (beside the file, as the file's path was given), `verified` (whether the two files' exposure records (4) are byte for byte the same, so the bytes say they are one recording's; records that are empty in both, or of more than 64 MiB, aren't compared), `why` (when not verified, why: the two are paired by name only, and a record that can't be read is named by its file, master or LRV; else null). Null when there is no such file, the file has no trailer, its name isn't an Insta360 camera's, or it is lens 1's file (`_10_`) of a camera that writes one file a lens; the agent's `probe` also leaves it out when the other file isn't beneath a root |
| `exposure_entries` | integer, or null | How many 16-byte items an Insta360 trailer's exposure record (4) holds: one a frame the camera exposed, from a few before the tracks' first. Null when the file has no trailer, its trailer no exposure record, or the record can't be read (a `bad_trailer` warning says why) |
| `imu` | object, or null | What an Insta360 trailer's IMU record (3) holds (M4.9), from the trailer's index and two 20-byte items read at the record's start and end, never its whole payload (some 72 MB an hour): `samples` (the record's size over its item size), `rate_hz` (the mean rate, `(samples − 1)` over the span from the first item's stamp to the last; null with fewer than two samples, stamps that don't increase, or the float form, whose ends aren't read), `form` (`raw`, 20-byte items as the X5 writes, or `float`, 56-byte items as older cameras write, by the metadata's field 62) and `model_measured` (whether the camera's IMU was measured against its picture, as only the X5's is: only then can M4 stabilise the file). An LRV gives its master's. Null when the file has no trailer, no IMU record or an empty one, or no metadata to tell its form, or when the record isn't whole items or its ends can't be read (a `bad_trailer` warning says why) |
| `records` | array, or null | The records an Insta360 trailer's index lists that lie inside the trailer: `id` and `size` (the record's bytes, without its footer). A slot whose record runs into the index or past the file is left out, with a `bad_trailer` warning. Null when the file has no trailer or its trailer can't be read (a `bad_trailer` warning says why) |
| `structure` | object | How much of the structure was checked for damage: `{"check": "full"}` (MP4/MOV: every top-level box and the sample tables in `moov`, but not a fragmented file's fragments: the sample tables in its `moof` boxes (`trun`) aren't checked), `{"check": "length"}` (Matroska: only the Segment's length), or `{"check": "none", "why": string}` |
| `damage` | array of problems | Why the file looks truncated or corrupt; empty for a healthy file |
| `warnings` | array of problems | What may keep a stream from playing, without damage |
| `ffmpeg_log` | array of strings | FFmpeg's warnings and errors while reading the file, each one whole line, starting with the context that logged it (`[aac] ...`) when FFmpeg gives one; a repeated line once with a count, at most 32. Healthy files can have some |

A stream:

| Field | Type | What |
|---|---|---|
| `index` | integer | FFmpeg's stream index |
| `kind` | string | `video`, `audio`, `data`, `subtitle`, `attachment` or `unknown` |
| `codec` | string or null | FFmpeg's codec name, such as `hevc` |
| `codec_tag` | string or null | The container's four-character code, such as `hvc1`; bytes that aren't printable are `\xNN` |
| `profile` | string or null | As FFmpeg names it, such as `Main 10` |
| `level` | integer or null | As FFmpeg reads it, such as `31` for H.264 level 3.1 |
| `time_base` | rational | Seconds per tick |
| `start_pts` | integer or null | The first timestamp, in ticks |
| `duration` | time or null | |
| `frames` | integer or null | The frame or packet count the container gives |
| `avg_frame_rate` | rational or null | Frames per second |
| `r_frame_rate` | rational or null | FFmpeg's guess at the base frame rate |
| `bit_rate` | integer or null | Bits per second |
| `disposition` | array of strings | Any of `default`, `dub`, `original`, `comment`, `attached_pic` |
| `handler` | string or null | The track's handler name |
| `language` | string or null | Left out (null) when `und` |
| `video` | object or null | `width` and `height` (integers, 0 when FFmpeg doesn't know them); `sample_aspect` (rational), `pix_fmt`, `bit_depth`, `chroma_subsampling` (`[log2 horizontal, log2 vertical]`, `[1, 1]` for 4:2:0) and `rotation_deg` (the display matrix's rotation), each null when unknown; `color` (`range`, `matrix`, `primaries`, `transfer`, `chroma_location`) and `field_order` (`progressive`, `tt`, `bb`, `tb` or `bt`), FFmpeg's names: `unknown` when the file doesn't say (`unspecified` for `chroma_location`), and null only for a value this FFmpeg has no name for |
| `audio` | object or null | `sample_rate`, `channels`, `layout` and `sample_fmt` (strings or null), and `opus_mapping_family` (an MP4 Opus track's channel mapping family from its `dOps` box, 2 for ambisonics; null otherwise) |
| `spherical` | object, or absent | Absent when the track has no spherical metadata. `v2` (Spherical Video V2: `stereo` (`mono`, `top_bottom`, `left_right`, `stereo_custom`, `unknown` for a value the specification doesn't define, or null), `stereo_value` (the `st3d` byte it came from, or null), `metadata_source`, `pose_yaw`, `pose_pitch`, `pose_roll` (degrees), `projection` (`{"type": "equirect", "top", "bottom", "left", "right"}` with crop bounds as 0.32 fixed-point fractions, `{"type": "cubemap", "layout", "padding"}`, `{"type": "mesh"}`, `{"type": "other", "fourcc"}`, or null)), `v1` (the V1 XML: `spherical`, `stitched`, `projection_type`, `stereo_mode`, `stitching_software`, `raw_xml`), `spatial_audio` (SA3D: `version`, `ambisonic_type` (the byte as stored: its top bit is head-locked stereo), `head_locked_stereo` (two non-diegetic channels follow the ambisonic ones), `ambisonic_order`, `channel_ordering`, `normalization`, `channel_map`); each null when missing. An MP4's come from its boxes; a Matroska or WebM file's `v2` comes from what FFmpeg's demuxer read (`ProjectionType` and `StereoMode`), with `metadata_source` null and no `v1` or `spatial_audio` |
| `tags` | object of strings | The stream's metadata |

Text read from the file (tags, handler names, `evidence`, FFmpeg's log)
is the file's, not Spherecut's: treat it as untrusted.

Example: a good clip and a missing file, printed as one line, shown here
indented:

```json
{
  "schema": "spherecut.probe/1",
  "ok": false,
  "result": {
    "files": [
      {
        "path": "grid-h264-25.mp4",
        "ok": true,
        "report": {
          "path": "grid-h264-25.mp4",
          "file_size": 71039,
          "container": {
            "format": "mov,mp4,m4a,3gp,3g2,mj2",
            "format_long": "QuickTime / MOV",
            "duration": {"exact": "1", "seconds": 1.0},
            "start_time": {"exact": "0", "seconds": 0.0},
            "bit_rate": 568312,
            "tags": {"compatible_brands": "isomiso2avc1mp41", "encoder": "Lavf60.16.100", "major_brand": "isom", "minor_version": "512"}
          },
          "streams": [
            {
              "index": 0, "kind": "video", "codec": "h264", "codec_tag": "avc1", "profile": "High", "level": 31,
              "time_base": "1/12800", "start_pts": 0,
              "duration": {"exact": "1", "seconds": 1.0},
              "frames": 25, "avg_frame_rate": "25", "r_frame_rate": "25", "bit_rate": 361416,
              "disposition": ["default"], "handler": "VideoHandler", "language": null,
              "video": {
                "width": 1024, "height": 512, "sample_aspect": null, "pix_fmt": "yuv420p", "bit_depth": 8,
                "chroma_subsampling": [1, 1],
                "color": {"range": "tv", "matrix": "bt709", "primaries": "bt709", "transfer": "bt709", "chroma_location": "center"},
                "field_order": "progressive", "rotation_deg": null
              },
              "audio": null,
              "spherical": {
                "v2": {
                  "stereo": "mono", "stereo_value": 0, "metadata_source": "Spherecut",
                  "pose_yaw": 0.0, "pose_pitch": 0.0, "pose_roll": 0.0,
                  "projection": {"type": "equirect", "top": 0, "bottom": 0, "left": 0, "right": 0}
                },
                "v1": null,
                "spatial_audio": null
              },
              "tags": {"handler_name": "VideoHandler", "language": "und", "vendor_id": "[0][0][0][0]"}
            },
            {
              "index": 1, "kind": "audio", "codec": "aac", "codec_tag": "mp4a", "profile": "LC", "level": null,
              "time_base": "1/48000", "start_pts": 0,
              "duration": {"exact": "1", "seconds": 1.0},
              "frames": 48, "avg_frame_rate": null, "r_frame_rate": null, "bit_rate": 184472,
              "disposition": ["default"], "handler": "SoundHandler", "language": null,
              "video": null,
              "audio": {"sample_rate": 48000, "channels": 2, "layout": "stereo", "sample_fmt": "fltp", "opus_mapping_family": null},
              "tags": {"handler_name": "SoundHandler", "language": "und", "vendor_id": "[0][0][0][0]"}
            }
          ],
          "mp4": {
            "brand": "isom",
            "top_level": [["ftyp", 32], ["free", 8], ["mdat", 68736], ["moov", 2263]], "top_level_omitted": 0,
            "trailing_bytes": 0, "truncated": null, "warnings": []
          },
          "camera": {
            "vendor": null, "model": null, "firmware": null, "serial": null, "layout": "equirect_tagged",
            "evidence": ["spherical video metadata present", "encoder = Lavf60.16.100"]
          },
          "lenses": null, "calibration": null, "geometry": null, "companion": null, "exposure_entries": null, "imu": null, "records": null,
          "structure": {"check": "full"},
          "damage": [],
          "warnings": [],
          "ffmpeg_log": []
        }
      },
      {
        "path": "missing.mp4",
        "ok": false,
        "error": {
          "code": "not_found",
          "message": "missing.mp4: No such file or directory (os error 2)",
          "path": "missing.mp4"
        }
      }
    ]
  },
  "error": {
    "code": "files_failed",
    "message": "1 of 2 files failed: missing.mp4: No such file or directory (os error 2)"
  },
  "warnings": []
}
```

An Insta360 X5 master, beside its LRV; parts of its report, the serial
hidden:

```json
"camera": {
  "vendor": "Insta360", "model": "Insta360 X5", "firmware": "v1.1.22_build1", "serial": "<serial>", "layout": "insta360_dual_fisheye",
  "evidence": ["Insta360 trailer magic at end of file, inside an `inst` box", "the trailer's metadata (record 1) gives model Insta360 X5, firmware v1.1.22_build1, its serial"]
},
"lenses": {"tracks": [0, 1], "binding": "reversed", "evidence": "On stand-in clips, a wall and a turn: the lenses stitch; the lens order is indistinguishable at the seam; the V6 reading, the lens angles, V3 or V6, the translation and up and down are open. Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md", "screen_side": null},
"calibration": {
  "generations": ["v1", "v2", "v3", "v6"], "in_use": "v6", "canvas": [10752, 5376],
  "window": {"src": [5376, 5376], "dst": [5312, 5312], "offset": [0, 0]}, "hash": "840fcc4eb186a389"
},
"geometry": {"status": "provisional", "evidence": "On stand-in clips, a wall and a turn: the lenses stitch; the lens order is indistinguishable at the seam; the V6 reading, the lens angles, V3 or V6, the translation and up and down are open. Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md", "notice": null},
"companion": {"path": "LRV_20261022_165451_01_004.lrv", "verified": true, "why": null},
"exposure_entries": 122,
"imu": {"samples": 4064, "rate_hz": 1005.0939934811132, "form": "raw", "model_measured": true},
"records": [{"id": 1, "size": 3965}, {"id": 2, "size": 1228840}, {"id": 3, "size": 81280}, {"id": 4, "size": 1952}, {"id": 9, "size": 5520}, {"id": 10, "size": 35}, {"id": 11, "size": 30705}, {"id": 22, "size": 8306836}, {"id": 28, "size": 12793}, {"id": 29, "size": 189}]
```

A file cut short, which FFmpeg still opens, has both its report and its
error; parts of that entry:

```json
"error": {"code": "truncated", "message": "bad-trunc-end.mp4 is damaged: the file ends 4847 bytes into the 4947-byte `moov` box at offset 64815: it was cut short", "path": "bad-trunc-end.mp4"}
"damage": [{"code": "truncated", "message": "the file ends 4847 bytes into the 4947-byte `moov` box at offset 64815: it was cut short"}]
"truncated": {"fourcc": "moov", "offset": 64815, "header_len": 8, "size": 4947, "present": 4847}
```

## `spherecut doctor [--render-node <PATH>] [--file <FILE>] --json`

`result` is doctor's report, whether or not it found errors:

| Field | Type | What |
|---|---|---|
| `distro` | string | `fedora`, `arch` or `other`, which words the fixes |
| `ffmpeg_version` | string | |
| `libraries` | object of strings | Each FFmpeg library's version, such as `"libavcodec": "60.31.102"` |
| `hw_device_types` | array of strings | The hardware device types this FFmpeg was built with |
| `decoders`, `encoders` | arrays | The codecs doctor looks for: `name`, `available` (bool), `hw` (the device types a decoder can use; empty for encoders) |
| `gpu` | object | `render_node` (the node checked for VA-API), `vendor` (`amd`, `intel`, `other` or `unknown`), `vendor_id` (`"0x1002"`, or null) |
| `devices` | array | Each hardware device opened: `kind` (`vaapi`, `vulkan`), `device` (or null for the default), `ok`, `error` (or null), `name` (for `vulkan`, the Vulkan device the context runs on, which may be a CPU device such as llvmpipe; null for `vaapi`, and when it didn't open), `ffmpeg_log` |
| `vulkan_devices` | array | Every Vulkan device FFmpeg's Vulkan instance lists: `name`, `device_type` (`integrated_gpu`, `discrete_gpu`, `virtual_gpu`, `cpu` (a software rasterizer: no GPU acceleration) or `other`), `vendor_id` and `device_id` (hex strings), `api_version`, `driver` and `driver_info` (or null), `used_by_ffmpeg` (whether doctor's Vulkan checks ran on it: FFmpeg's default Vulkan device, which on a machine with two GPUs need not be the GPU behind `render_node`, D38), `dmabuf_import` (whether it has `VK_EXT_external_memory_dma_buf` and `VK_EXT_image_drm_format_modifier`, which zero copy needs of the GPU that renders, slice 5b), `shared_decode` (whether the renderer's device on it could be shared with FFmpeg's Vulkan Video, slice 5b's path B: Vulkan 1.3, the video decode extensions, a decode queue family and a compute family with two queues besides wgpu's) and `shared_decode_reason` (why not, as the renderer says when it opens the device; null when it could be) |
| `zero_copy` | boolean | Whether the viewer keeps any decoded frames on the GPU: `zero_copy_mode` isn't `off` |
| `zero_copy_mode` | string | Which frames the viewer keeps on the GPU, as `SPHERECUT_ZERO_COPY` sets it (slice 5b, D25): `vulkan` by default (Vulkan Video decoding on the renderer's own device where it has `shared_decode`), `all` with `1` (VA-API frames imported as DMA-BUFs too where the rendering GPU has `dmabuf_import`), `off` with `0` (every frame copied through RAM) |
| `decode_checks`, `encode_checks` | arrays | One decode or encode of one format on one path: `format` (such as `HEVC Main 10`), `path` (`software`, `vaapi` or `vulkan`), `codec` (the FFmpeg decoder or encoder), `result` (`works`, `fails` or `not_tested`: no device to test on, or an encode on an AMD GPU's VA-API, whose encoders Spherecut leaves alone unless `SPHERECUT_VAAPI_ENCODE=1`, D81; `reason` says which), `reason` (or null), `fault` (`ffmpeg`, `driver`, `wrong_output`, or null), `ffmpeg_log` |
| `export_encoders` | array | The encoder `spherecut render --encoder auto` uses for each of `encode_checks`' formats, in their order: `format` and `encoder` (FFmpeg's name: the VA-API encoder where its check works, else the software one, `libx264`, `libx265` or `libsvtav1`; null when this FFmpeg has neither). H.264 wider than 4096 is libx264's whatever this says (M2 plan section 8.3) |
| `issues` | array | Each problem: `severity` (`error`, `warning` or `info`), `what`, `impact`, `fix` (for people: lines separated by `\n`, each a shell command, the exact `dnf` or `pacman` command where a package fixes it, or a sentence where no command does. A command may be followed by three spaces and a note, as in `sudo dnf swap mesa-vulkan-drivers mesa-vulkan-drivers-freeworld   (RPM Fusion free: ...)` or `sudo usermod -aG render "$USER"   then log out and back in`, so the command is what comes before the first three spaces. Nothing marks a sentence apart from a command: don't run a line unread) |

The run fails with `doctor_errors` exactly when an issue's severity is
`error` (with `--file`, also with the file's code when it can't be
probed, below); the report comes with the error. Example, on a machine with no
GPU (lavapipe only), with the lists shortened:

```json
{
  "schema": "spherecut.doctor/1",
  "ok": true,
  "result": {
    "distro": "other",
    "ffmpeg_version": "6.1.1-3ubuntu5",
    "libraries": {"libavcodec": "60.31.102", "libavformat": "60.16.100", "libavutil": "58.29.100", "libswresample": "4.12.100", "libswscale": "7.5.100"},
    "hw_device_types": ["vdpau", "cuda", "vaapi", "qsv", "drm", "opencl", "vulkan"],
    "decoders": [{"name": "hevc", "available": true, "hw": ["cuda", "vaapi", "vdpau", "vulkan"]}],
    "encoders": [{"name": "libx264", "available": true, "hw": []}],
    "gpu": {"render_node": "/dev/dri/renderD128", "vendor": "unknown", "vendor_id": null},
    "devices": [
      {"kind": "vaapi", "device": "/dev/dri/renderD128", "ok": false, "error": "Invalid argument", "name": null,
       "ffmpeg_log": ["[AVHWDeviceContext] No VA display found for device /dev/dri/renderD128."]},
      {"kind": "vulkan", "device": null, "ok": true, "error": null, "name": "llvmpipe (LLVM 20.1.2, 256 bits)", "ffmpeg_log": []}
    ],
    "vulkan_devices": [
      {"name": "llvmpipe (LLVM 20.1.2, 256 bits)", "device_type": "cpu", "vendor_id": "0x10005", "device_id": "0x0000",
       "api_version": "1.4.318", "driver": "llvmpipe", "driver_info": "Mesa 25.2.8-0ubuntu0.24.04.4 (LLVM 20.1.2)", "used_by_ffmpeg": true, "dmabuf_import": false}
    ],
    "zero_copy": true,
    "zero_copy_mode": "vulkan",
    "decode_checks": [
      {"format": "H.264 High", "path": "software", "codec": "h264", "result": "works", "reason": null, "fault": null, "ffmpeg_log": []},
      {"format": "H.264 High", "path": "vulkan", "codec": "h264", "result": "fails", "reason": "the Vulkan driver cannot decode this format", "fault": "driver",
       "ffmpeg_log": ["[h264] Device does not support the VK_KHR_video_decode_queue extension!"]}
    ],
    "encode_checks": [
      {"format": "H.264", "path": "vaapi", "codec": "h264_vaapi", "result": "not_tested", "reason": "no VA-API device (Invalid argument)", "fault": null, "ffmpeg_log": []}
    ],
    "export_encoders": [
      {"format": "H.264", "encoder": "libx264"}
    ],
    "issues": [
      {"severity": "warning", "what": "no DRM render node at /dev/dri/renderD128",
       "impact": "decode and encode fall back to the CPU, which is far slower at 5.7K and up",
       "fix": "no GPU driver is loaded; in a VM or container, pass the GPU through (for example `--device /dev/dri`)"}
    ]
  },
  "warnings": []
}
```

With an error, `ok` is false, the exit status is 1, and the envelope
adds:

```json
"error": {"code": "doctor_errors", "message": "doctor found 1 error: FFmpeg has no HEVC decoder"}
```

With `--file`, `result` adds `file`, what doctor found of a camera's
file (M3 plan 5.4): whether it can be stitched, and each lens stream's
first frame decoded on the path `frame --decoder auto` takes (VA-API on
the render node doctor checked, else software; D39). The viewer chooses
its own decoder from doctor's checks and may take another: Vulkan
Video, on a discrete GPU where it works. Without `--file` there is no `file`.

| Field | Type | What |
|---|---|---|
| `path` | string | The file, as given |
| `camera` | string or null | The camera as probe names it: its model, with the vendor in front when the model doesn't start with it (`Insta360 X5`) |
| `firmware` | string or null | The firmware the file names, as written (`v1.1.22_build1`) |
| `stitchable` | boolean | Whether it can be stitched: two lens streams that decode, in its trailer the calibration the camera says it uses, one a stitch can read, and a camera whose files Spherecut's table of cameras (M3 plan 5.3) stitches, which every camera's entry does: the one row that refuses is of no camera, the tests' |
| `calibration` | string or null | That calibration's generation (`v6` on the X5), as probe's `calibration.in_use` |
| `lenses` | array | Each lens stream (probe's `lenses.tracks`; the first video stream alone for a file without them, and none for a file with no video stream): `stream` (FFmpeg's index), `decodes` (whether its first frame decoded), `source` and `decode` (as frame's, below; null when it wasn't opened or decoded), `error` (why not, an error as in the envelope; or null) |
| `geometry` | string | How sure the lenses' geometry is: the `status` of the entry for the file's camera in Spherecut's table of cameras (M3 plan 5.3), as probe's `geometry` gives it, or for a file without one (no calibration a stitch reads) the entry for the model and firmware the file names, the X5's for a file that names none. `provisional` for every camera: the X5's entry is what M3.6's fit on clips 8 and 10 left, provisional until takes 14 and 15 (M3.12), and a camera with no row of its own gets the X5's |
| `missing` | array of strings | What keeps it from being stitched, for people; empty when nothing does. A trailer that is there but can't be read says so with probe's `bad_trailer` message, a calibration the camera names (field 136) that doesn't parse is told apart from one it doesn't name, one that parses but that a stitch can't read says why (`a calibration a stitch can read: ...`), and a camera the table says isn't stitchable is `a camera Spherecut stitches: ...` in the words frame's refusal of the pair gives |
| `summary` | string | One line for people: the camera, its firmware and the geometry, such as `Insta360 X5 v1.1.22, geometry provisional` |
| `warnings` | array of warnings | What probing the file warned of (its damage, and its warnings with `bad_trailer` among them, each naming the file) and what decoding its lenses warned of, each once, as frame's warnings |

A file that can't be stitched doesn't fail the run, nor does one that
probes but has no video stream (an audio file, say): its `lenses` are
empty and `missing` starts with `a video stream`. One that can't be
probed fails it with probe's code for the file (`not_found`,
`not_media`, `truncated`, ..., as in "Codes") and exit 1, in place of
`doctor_errors`; `file` is null and the machine's report comes with
the error. An X5 master's `file`, on a machine without a render node:

```json
"file": {
  "path": "VID_20261022_165451_00_004.insv", "camera": "Insta360 X5", "firmware": "v1.1.22_build1",
  "stitchable": true, "calibration": "v6",
  "lenses": [
    {"stream": 0, "decodes": true, "source": {"stream": 0, "codec": "hevc", "size": {"width": 3840, "height": 3840}, "pix_fmt": "yuvj420p"},
     "decode": {"path": "software", "transfer": "system",
                "fallback": {"from": "vaapi", "code": "hw_unavailable", "reason": "no VA-API device: no render node at /dev/dri/renderD128"}},
     "error": null},
    {"stream": 1, ...}
  ],
  "geometry": "provisional", "missing": [], "summary": "Insta360 X5 v1.1.22, geometry provisional", "warnings": []
}
```

Without `--json`, the text adds the same after the machine's report,
with a `missing:` line for each thing missing and a `warning:` line for
each warning; the camera's name and firmware, which are the file's,
print with their control characters escaped as `\xNN`, as probe's text
prints the trailer's model, firmware and serial and the container's
tags:

```
File VID_20261022_165451_00_004.insv
  Insta360 X5 v1.1.22, geometry provisional
  can be stitched: yes, with its v6 calibration
  stream #0  hevc 3840x3840 yuvj420p, decodes on software, not on vaapi: no VA-API device: no render node at /dev/dri/renderD128
  stream #1  hevc 3840x3840 yuvj420p, decodes on software, not on vaapi: no VA-API device: no render node at /dev/dri/renderD128
```

## `spherecut frame <FILE> -o <OUT.png> [options] --json`

One frame of a stitched equirect, rendered through a virtual camera
into a PNG (`spherecut frame --help` lists the options; the README shows
them in use); or with `--project <P>` instead of the file, the frame of
the project's sequence at a time, as `spherecut render` renders it
before its encode (below, and D51); or a camera's pair of lenses
stitched, on the GPU or with `--reference` on the CPU (M3.5, on the GPU
since M3.7; below), and with `--stabilize` turned by the camera's own
IMU (M4.8; below). Without `--json`, a run that wrote the frame prints
one line on stdout (`wrote out.png: 1920×1080 rectilinear 100° at 0.4 s
(frame 12, pts 12012), decoded on VA-API, rendered on ...`), and its
warnings and errors go to stderr, as log lines and an `error:` line.

The run, in order: the command line; the output (refused before any
work if something is there, below); probe, through the same confinement
as `spherecut probe` (D24), and the layout check; the GPU (`--adapter`),
or the CPU reference with `--reference`; the decoder (`--decoder`, on
the rendering GPU's render node, D39); an exact seek; the render; the
PNG. Whatever fails first is the run's `error`, and nothing is written.

**`--project`.** `--time` and `--frame` are then sequence time:
`--time T` from the sequence's start, showing the frame on screen at T
(the last that starts at or before it), and `--frame N` counting at the
sequence's rate; at or past the sequence's end is `out_of_range`. The
project and its clip load as `render` loads them, with the same codes
(`not_yet` for a GoPro EAC pair until M3.18, `media_offline`,
`not_equirect` where the export would refuse the file, a camera's
pair whose lenses the frame lock refuses among them, in the words
`render` gives, before anything renders, and `media_changed` and
`provisional_geometry` as warnings); a camera's two fisheye lenses
that lock render stitched by the project's source, as the export
renders them, and turned by the media's `stabilize` block as the export
turns them (M4.8: `result.stabilize`, or `not_stabilized` where it
can't be applied). The view, the
size and the filter are the project's: the views the export renders the
frame through (several over the shutter with motion blur), the
sequence's output size, and the export's filter, `aniso` where the GPU
has it. So `--yaw`, `--pitch`, `--roll`, `--fov`, `--projection`,
`--morph-to`, `--morph`, `--size`, `--filter`, `--equirect`, `--stream`,
`--reference`, the pair's flags (below), `--stabilize` and its flags,
and a FILE are usage errors with it.

**A sequence of clips** (M5.2, D122). The frame shown at a time is the
topmost unmuted video track's clip there, as the export's, and that
clip's media loads and is refused as `render` refuses it, an offline
one named by its clip; no other clip's media is looked at, so a frame
of one clip says nothing of the rest (`render` and agents' `check` look
at every one). The view is that clip's,
at its own time (the sequence's time less where the clip starts), and
`frame.time` is its file's. In a gap, where no video clip shows, the
PNG is black at the output's size and `--depth`, as the export's gap
frame is, and nothing is decoded or rendered: `frame`, `view`,
`decode`, `color` and `source` are null and `filter` and `renderer`
are `none`; the line for people says "in a gap: no clip shows". A
frame of a camera's pair clip past where the pair ends (its shorter
lens) is `out_of_range`, naming the clip, where the export shows what
lies under the clip there instead (the plan's one known difference,
m5-plan amendment 2). A project of one clip at the sequence's start
gives what it gave before M5.2, byte for byte.

**`--projection equirect`.** The whole sphere, turned by `--yaw`,
`--pitch` and `--roll` (`ViewParams::equirect`) and drawn at `--size`,
which it doesn't hold to 2:1 (a standard equirect is 2:1, such as
`--size 2048x1024`; the default 1920x1080 stretches it), on any file
the run renders: a stitched equirect on the GPU or with `--reference`,
and a camera's pair. `--fov`, `--morph-to` and `--morph` are usage
errors with it, and `--morph-to equirect` is one on any projection.
`view` then says `projection` `equirect`, `fov` 360, `morph_to` null
and `morph` 0.

**A camera's pair of lenses (M3.5; on the GPU since M3.7).** A file
probe calls Insta360 dual fisheye (`camera.layout`
`insta360_dual_fisheye`), given without `--equirect`, `--stream` or
`--project`, is a pair. Both lens tracks (probe's `lenses.tracks`) are
decoded as any stream is, `--decoder` choosing how (a hardware decoder
that isn't there is `hw_unavailable`, exit 3), and with `--zero-copy`
each lens's frame stays on the GPU; each seeks exactly to the time
asked for, the two frames must show one time (else `damaged`), and the
pair is stitched through the view by the trailer's calibration and the
geometry of the camera's entry in Spherecut's table, at a stitch
distance of 2 m, with track 0 in front: on the GPU (`renderer` `gpu`,
`gpu` naming the adapter), or on the CPU reference with `--reference`
(`renderer` `reference`). `result.stitch` says how, and `decode` is
lens 0's. A trailer that can't be read or holds no
calibration fails the run with `not_equirect`, naming the record or
field at fault, and probe's `bad_trailer` warnings are the run's too,
as its damage is (`truncated`, `damaged`), as on any file. A pair whose
model has no entry in the table is stitched by the X5's, with a
`geometry_assumed` warning.
The pair's flags, each a usage error with `--project`, `--equirect` or
`--stream` and on a file that is no camera's pair:

- `--geometry key=value,...` changes the table's entry for the file
  (never the table's row alone) key by key: `binding=direct|reversed`,
  `canvas=a|b|c`, `turn=y|x`, `tz=as-stored|camera-centre` (how the
  stored translation gives lens 1's centre: as it stands, or as −Rᵀt),
  `upright=zero|plus90|minus90|half` and `generation=v3|v6`. Each key
  at most once; a key or value Spherecut doesn't know is a usage error
  naming it. `file=<path>` takes the whole geometry from a JSON file in
  the entry's place, and the other keys then change the file's: the
  file is a geometry's own JSON, or what `rig-fit --json` writes, whose
  `entry.geometry` is the one taken. It is the only way to the Euler
  convention, the V6 reading, a fitted canvas scale and fitted
  extrinsics, which have no key: the fit chooses among them. A file
  that can't be read, is larger than 16 MiB, isn't JSON or holds no
  geometry is a usage error that says which; its path can hold no
  comma. `stitch.geometry.status` is then `user`, and its `evidence`
  names the flag as given and the evidence of the geometry its keys
  went over: the entry's own, or with `file=` the file's geometry's,
  "in place of the table's entry", whose evidence it then leaves out. A
  geometry the calibration can't build a rig under (`generation=v6` on
  a file with only V3) is `not_equirect`.
- `--stitch-distance <n>m|inf`: where the lenses are stitched to meet,
  0.3 m or more, or infinitely far (q = 1/D, 0 for `inf`); 2 m by
  default.
- `--seam weights|difference` renders the stitch's debug picture
  through the view instead of the stitch: `weights` paints calibration
  block 0's weight red and block 1's blue (they sum to 1 wherever a
  lens covers, D64; the mask's margin grows as the picture coarsens, so
  an equirect coarser than about 2.5° a pixel leaves a gap at the seam
  that no lens covers, black there, which none from 160 pixels wide
  has: M3 plan amendment 5); `difference` paints |lens 0 − lens 1| × 8
  in linear light, the frame's gains applied, where both lenses see,
  and black elsewhere. That mode is unclamped, so the PNG clips it at
  1.
- `--lens 0|1` renders one lens's track raw, as it is coded (the flat
  pass, with no view: the view flags go unused, and `view` reports them
  as given), with no stitch and no calibration, on the GPU or with
  `--reference` on the CPU. N counts probe's `lenses.tracks` (the
  file's first two video streams, also when its trailer can't be read),
  never calibration blocks. A usage error with the other three, and
  `stitch` is null.

**`--stabilize lock|follow|free` (M4.8).** A camera's pair turned by
its own IMU, as a project's media at that mode is (m4-plan 7.1): `lock`
keeps the world still (level, and the heading the camera had at
`--lock-at`), `follow` levels the horizon and smooths the heading,
`free` smooths the whole turn. The IMU (record 3 of the trailer) is
read and analysed once, through the model's measured mount, and the
view is turned by `S` (display from rig) at the shown frame's own clip
time, placed on the IMU's clock by the file's exposure stamps and the
model's δ_cam (D108, D109). Its flags, each the project block's field
of that name:

- `--smoothing SECONDS`, 0 to 10, 1 by default (`smoothing_s`);
- `--heading-offset DEG`, −180 to 180, 0 by default, turning the
  stabilised picture to the right about its own up
  (`heading_offset_deg`);
- `--lock-at T`, Lock's reference, a clip time as `--time` takes it
  (`370f` included), from 0 to the file's end, 0 (the first frame) by
  default (`reference_s`); past the end it is a usage error: "--lock-at
  {t} s: Lock's reference is a time from 0 to the file's end at {d} s";
- `--sync-offset MS`, at most 3600000 either way, 0 by default,
  milliseconds added to the frames' clock to place them on the IMU's,
  as Sync measures it (`sync_offset_ms`).

`max_correction_deg` has no flag (null, no limit). `--stabilize off`, the
default, draws the frame as the lenses saw it and takes none of the four
flags (a usage error: "--smoothing: --stabilize off stabilises nothing;
give lock, follow or free with it"). The four without `--stabilize`, a
value out of its range, and `--stabilize` with `--project` are clap's
usage errors; `lock`, `follow` and `free` with `--equirect`, `--stream`
or `--lens` are usage errors in Spherecut's words ("--stabilize lock
turns a camera's pair through its view, and takes no --equirect"),
since M4 stabilises a camera's dual-fisheye pair only (an equirect's
frame isn't known to be the camera's; m4-plan amendment 3, item 63).
A file that is no camera's pair once probe has seen it fails with
`no_imu` (exit 1): "--stabilize: {file} isn't a camera's pair of lenses
(an Insta360 dual fisheye file), the only file Spherecut stabilises". A
pair with no IMU Spherecut can use (a model whose IMU was never
measured among them: the X5's is the only one) fails with `no_imu`;
frames outside the IMU's span are drawn as at off with
`not_stabilized`. `--seam` and `--reference` go with it.

`result`, only when the PNG was written:

| Field | Type | What |
|---|---|---|
| `output` | string | The PNG written, as given to `-o` |
| `frame` | object, or null | The frame rendered: `pts` (integer, in ticks of the stream's time base) and `time` (a frame time, in clip time). Null for a gap's frame of a sequence (M5.2) |
| `requested` | frame time | What `--time` or `--frame` asked for (0 when neither was given). With `--time`, a plain time; with `--frame N` (or `--time Nf`), `frame` is N, and the time is that frame's start on a constant-rate stream. `--time 0.5` shows the frame on screen at 0.5 s: the last one that starts at or before it, so `frame.time` may be earlier than `requested`. With `--project`, in sequence time, and `frame` is the source frame the sequence's frame shows |
| `exactness` | string | `exact`: the frame is the one asked for. The only value in version 1; a seek that can't be exact fails the run instead |
| `size` | object | `width`, `height`: the PNG's, as `--size` asked (16 to 16384 each, and within the GPU's texture limit); with `--project`, the sequence's output size |
| `depth` | integer | Bits per channel of the PNG: 8 or 16 (`--depth`) |
| `view` | object, or null | Null for a gap's frame of a sequence (M5.2). The virtual camera as given: `yaw` (degrees to the right), `pitch` (up), `roll` (clockwise as seen from behind the camera), `fov` (horizontal, degrees), `projection` (`rectilinear`, `fisheye`, `stereographic` or `equirect`), `morph_to` (one of the first three, or null) and `morph` (0 is `projection`, 1 is `morph_to`). `--projection equirect` has `fov` 360. With `--project`, the keyed camera at the frame's time, its `fov` the output frame's, to a millionth of a degree; for a 360 output, `projection` is `equirect`, `fov` 360, and the angles are the output's turn. Under `--lens`, the flags as given, unused |
| `filter` | string | `iso` or `aniso`: the filter rendered with, `iso` where `--filter aniso` met a device without anisotropy (a warning says so); with `--project`, the export's; `none` for a gap's frame of a sequence (M5.2) |
| `renderer` | string | `gpu`, or `reference` for `--reference`'s CPU render; `none` for a gap's frame of a sequence (M5.2) |
| `decode` | object, or null | `path` (`software`, `vaapi` or `vulkan`: where the frame was decoded), `transfer` (how it left the decoder: `system`, decoded in system memory; `downloaded`, copied from the device; `drm_prime`, exported as DMA-BUFs and imported by the GPU; `vulkan`, decoded by Vulkan Video on the renderer's own device and copied out there; only `--zero-copy` asks for these two) and, when a hardware decode went on in software, `fallback`: `from` (`vaapi` or `vulkan`), `code` (`hw_unavailable`, no device; `hw_unsupported`, the device turned the stream down; `hw_failed`, it failed on a frame) and `reason` (for people). `--decoder auto` on a machine without a render node has `fallback` without trying the device. Null for a gap's frame of a sequence (M5.2) |
| `gpu` | object, or null | The adapter rendered on: `name`, `driver`, `driver_info` (strings, as Vulkan gives them), `device_type` (`discrete_gpu`, `integrated_gpu`, `virtual_gpu`, `cpu` for a software rasterizer such as lavapipe, or `other`). Null for `--reference` |
| `color` | object, or null | Null for a gap's frame of a sequence (M5.2). The colour the frame was decoded as: `codes` (the file's H.273 codes as FFmpeg numbers them: `primaries`, `transfer`, `matrix`, `range`, `chroma_location`, integers), and what the renderer used: `range` (`limited` or `full`), `matrix` (`bt709`, `bt601`, `bt2020_ncl`, `smpte240m`, `fcc` or `identity`), `transfer` (`sdr`, `pq`, `hlg` or `linear`), `primaries` (`bt709`, `bt2020` or `other`), `siting` (`left`, `center`, `top_left`, `top`, `bottom_left` or `bottom`), and `assumed`: for each of those five, whether a default rule chose it because the file left it unspecified (D30) |
| `source` | object, or null | Null for a gap's frame of a sequence (M5.2). The stream the frame came from: `stream` (FFmpeg's index; `--stream` picks one, the first video stream otherwise, with `--project` the clip's, with `--lens` the lens's, and for a stitched pair track 0's, whose frame `frame`, `decode` and `color` also are), `codec` (FFmpeg's name, such as `hevc`), `size` (`width`, `height`: the decoded picture, after the codec's cropping) and `pix_fmt` (the decoder's pixel format, as FFmpeg names it, such as `yuv420p10le`; a hardware decode names the format it downloads, such as `nv12` or `p010le`) |
| `sequence` | object, or null | With `--project`, the sequence's frame rendered: `project` (the file, as given), `frame` (a frame time in sequence time, with `frame` its index at the sequence's rate), `output` (`flat` or `equirect`), `views` (the views averaged over the shutter for motion blur: 1 without it) and `capped` (true when blur needed more than 64 views and has 64). Null without `--project` |
| `stitch` | object, or null | A camera's pair stitched: a file's (above), or with `--project` a project's `dual_fisheye` source, by the project's own numbers. `geometry` (`status`, `provisional`, `settled`, `fitted` or `user`, `evidence` and `notice`, as probe words them; `user` under `--geometry`, whose edits start from the file's entry, so that its `notice` stays; with `--project`, the source's stored status and evidence, `notice` null), `calibration` (the trailer's calibration, by the 16 hex digits of `calibration.hash` probe prints; with `--project`, the hash of the source's calibration snapshot), `distance_m` (`--stitch-distance` in metres, 2 by default; with `--project`, 1/q of the source's tune; null for `inf`, q 0) and `lenses`: lens 0's then lens 1's `track` (its index in probe's `lenses.tracks`; with `--project`, in the source's `tracks`, 0 then 1), `stream` (FFmpeg's index) and `pts` (the frame decoded, in ticks of that stream's time base: both equal `frame.pts` on a file whose tracks share a time base, as the X5's do). Null for any other source (with `--project`, an `equirect` source), and under `--lens` |
| `stabilize` | object, or absent | The stabilisation the frame was turned by (M4.8): `--stabilize`'s block, or with `--project` the clip's media's. `mode` (`lock`, `follow` or `free`), `smoothing_s`, `heading_offset_deg`, `max_correction_deg` (null for no limit), `reference_s` (Lock's reference, clip seconds) and `sync_offset_ms`, as the project's block has them; `imu_time_s` (the shown frame's time on the IMU's clock, seconds: its exposure stamp plus the model's δ_cam plus `sync_offset_ms`); `s_deg` (`yaw`, `pitch`, `roll`: `S`, display from rig, as Spherecut's angles in degrees to a millionth, for a reader's eye only); `frames_outside` (frames of the file outside the IMU's span: always 0 here, since a file with any is drawn as at off); `model` (the camera whose measured IMU was used, `X5`) and `clock` (`exposure`, the file's exposure stamps, or `pts`, the stream's own times, which only `sync_offset_ms` places). **Absent** (not null) at off, without `--stabilize`, and where stabilisation was asked for and couldn't be applied (`not_stabilized` says why), so such a document is byte for byte what M3 printed |

Every field is there in every result; `morph_to`, `gpu`, `sequence`,
`stitch` and `stitch.distance_m` are the fields that may be null, and
with `--project` `frame`, `view`, `decode`, `color` and `source` too,
for a gap's frame of a sequence (M5.2); and
`fallback`, `frame.time.frame`, `requested.frame` (there only for
`--frame N` or `--time Nf`) and `stabilize` (there only for a frame
turned by its IMU) the ones that may be absent.

**The output.** Without `--overwrite`, anything at `-o` fails the run
with `output_exists` before any work, a link included (even one to
nothing), and the PNG is written to a temporary file next to it and
then linked into place only if nothing has appeared there since (D16):
a file that appeared while the frame was rendered is left alone, and
the run fails with `output_exists`. With `--overwrite`, links are
followed and a regular file there is replaced in one rename. A
directory, pipe, socket or device at `-o` is `not_a_file` either way,
and so is a name that can only be a directory's (ending in `/` or
`/.`), whether or not it exists. A failed or interrupted run leaves no
output and no temporary file; only a second Ctrl+C, which kills the
process, may leave a temporary file (named
`.spherecut-<16 hex digits>.tmp`) beside the output.

**Ctrl+C.** frame handles SIGINT; probe and doctor don't. The handler
is installed after the command line and the output are checked, before
the temporary file is made; a Ctrl+C before that ends the process
(130, no document) with nothing to clean up. The first Ctrl+C stops a
seek or a read at once, a long seek included; during the other steps
(probe, the GPU's set-up, the render, the PNG's encode) it takes
effect when that step ends, which at a large `--size` can be seconds.
The run then ends with `cancelled`, exit 4, and its document. The
handler is installed once, with the default action restored as it
runs, so a second Ctrl+C ends the process at once, with no document
(130). A frame started with SIGINT ignored, as a shell script starts a
background job (`cmd &`), leaves it ignored: Ctrl+C doesn't stop it.

Example, on a machine without a GPU or a render node (lavapipe), as one
line, shown here indented:

```json
{
  "schema": "spherecut.frame/1",
  "ok": true,
  "result": {
    "output": "out.png",
    "frame": {"pts": 14014, "time": {"exact": "7007/15000", "seconds": 0.46713333333333334, "frame": 14}},
    "requested": {"exact": "1/2", "seconds": 0.5},
    "exactness": "exact",
    "size": {"width": 1280, "height": 720},
    "depth": 8,
    "view": {"yaw": 30.0, "pitch": -10.0, "roll": 0.0, "fov": 90.0, "projection": "rectilinear", "morph_to": null, "morph": 0.0},
    "filter": "iso",
    "renderer": "gpu",
    "decode": {
      "path": "software",
      "transfer": "system",
      "fallback": {"from": "vaapi", "code": "hw_unavailable", "reason": "no VA-API device: no render node at /dev/dri/renderD128"}
    },
    "gpu": {"name": "llvmpipe (LLVM 20.1.2, 256 bits)", "driver": "llvmpipe", "driver_info": "Mesa 25.2.8-0ubuntu0.24.04.4 (LLVM 20.1.2)", "device_type": "cpu"},
    "color": {
      "codes": {"primaries": 1, "transfer": 1, "matrix": 1, "range": 1, "chroma_location": 2},
      "range": "limited", "matrix": "bt709", "transfer": "sdr", "primaries": "bt709", "siting": "center",
      "assumed": {"range": false, "matrix": false, "transfer": false, "primaries": false, "siting": false}
    },
    "source": {"stream": 0, "codec": "hevc", "size": {"width": 1024, "height": 512}, "pix_fmt": "yuv420p10le"},
    "sequence": null,
    "stitch": null
  },
  "warnings": []
}
```

A camera's pair under `--reference --projection equirect` (the X5's
file, at its table's provisional geometry) ends its `result` so, the
fields above it as in the example, `renderer` `reference` and `gpu`
null:

```json
    "stitch": {
      "geometry": {"status": "provisional", "evidence": "On stand-in clips, a wall and a turn: the lenses stitch; the lens order is indistinguishable at the seam; the V6 reading, the lens angles, V3 or V6, the translation and up and down are open. Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md", "notice": null},
      "calibration": "840fcc4eb186a389",
      "distance_m": 2.0,
      "lenses": [{"track": 0, "stream": 0, "pts": 29029}, {"track": 1, "stream": 1, "pts": 29029}]
    }
```

The same pair under `--stabilize lock` ends its `result` with
`stabilize` after `stitch`; here frame 6 of synth's X5 file whose rig
turns at 30 °/s about its up (cli's
`frame_stabilize_lock_prints_its_object`), so Lock turns it back by 6°
of yaw to frame 0's heading:

```json
    "stabilize": {"mode": "lock", "smoothing_s": 1.0, "heading_offset_deg": 0.0, "max_correction_deg": null, "reference_s": 0.0, "sync_offset_ms": 0.0, "imu_time_s": 1.1985999999999999, "s_deg": {"yaw": -6.003314, "pitch": 0.0, "roll": 0.0}, "frames_outside": 0, "model": "X5", "clock": "exposure"}
```

A failed run has no `result`:

```json
{"schema":"spherecut.frame/1","ok":false,"error":{"code":"out_of_range","message":"no frame at 1.5 s: the clip runs from 0 to 1.001 s (its last frame starts at 0.968 s)","path":"grid-hevc10-2997.mp4"},"warnings":[]}
```

## `spherecut render <PROJECT> -o <OUT.mp4> [options] --json`

A project's sequence exported to an MP4 (M2 plan section 9, D51), with
the sequence's stored export settings; each flag overrides one of them
for this run and is not saved (`spherecut render --help` lists them):
`--preset` (a row of the export presets: `flat-16x9-1080` to
`flat-4x5-2160` and `360-3840`, `360-5760`, `360-7680`), `--codec`
(`h264`, `hevc`, `av1`), `--encoder` (`auto`, `vaapi`, `software`),
`--quality` (`high`, `medium`, `small`), `--range IN..OUT` (the part of
the sequence, each end as frame's `--time` takes it, such as `2..7.5`,
`1:00..90f`, `5..` or `..10`, `..` for all of it; without it, the
sequence's saved In and Out, held to its end, or all of it when none
is saved (M5.9); a project of one clip takes its trim whatever is
saved, and a saved In at or past the end marks nothing, so all of it is
rendered, each with `saved_range_unused`; the human start line names
the saved part it took),
`--draft` (half each side, rounded up to
a multiple of 8, with the encoder's fastest settings), `--audio`
(`copy`, `aac`, `none`), `--motion-blur`, `--eight-bit` (8-bit from a
10-bit source), `--decoder` (`auto`, VA-API on the rendering GPU's node
going on in software, as frame's `auto` does, and for a camera's pair
Vulkan Video where doctor's checks say it decodes the lenses' format,
else VA-API where they say VA-API does, else software, each device going
on in software if it can't; or `software`), `--adapter` and
`--overwrite`.

Without `--json`, a line on stderr says what is rendering, then one a
second how far it has got, and a run that wrote its file prints one
line on stdout (`wrote out.mp4: 600 frames (20 s) at 3840×1920, HEVC
10-bit in hevc_vaapi, aac audio, 45.1 MB, 14 checks passed`).

The run, in order: the command line; the output (refused before any work
if something is there, as frame's is); the project, loaded, and the
media of every clip on an unmuted track (M5.2), each probed and refused
as one clip's was, an offline one named by its clip; the flags'
changes; the GPU; the export's own refusals
(the encoder, the trim); then the export: decode, render and encode in
step, the last pass that writes the finished file, and the checks of
that file. Only then is it put at `-o`, or over what is there with
`--overwrite`, in one rename. Ctrl+C, a failure or a full disk leave
nothing at `-o`.

**A sequence of clips** (M5.2, D122). Each frame of the sequence is
the topmost unmuted video track's clip there, through that clip's view
at its own time, and black in a gap; `--range` is sequence time, and
`range` says the part exported. A project of one clip at the
sequence's start renders as it did before M5.2, its audio copied byte
for byte under `copy`. Any other sequence's audio is a mix, AAC at 48
kHz: the sum of every clip it hears (each clip on an unmuted track,
video or audio, but a video clip linked to an audio clip, whose sound
is its partner's), silence where there is none. It is first-order
ambiX only in a 360 export whose heard clips are all ambiX; otherwise
stereo, with `stereo_mix` where some of them are ambiX. `copy` for such
a sequence gives the mix with `audio_mixed`. 10-bit output comes from a
sequence whose every media shown is 10-bit (a file heard only, or whose
clips are all covered, counts for nothing, and neither is refused for
its picture). A clip on a muted track is left out, so one clip at the
start on a muted track renders black and silent, as a sequence. Warnings about one media's
placement begin "media {id}: ", and errors decoding a clip "clip {id}:
", where one clip's were bare.

**One envelope a line.** With `--json`, each line on stdout is a whole
envelope of schema `spherecut.render/1`, and `result.event` says which
line it is:

1. `start`, once the export has started: what it will do.
2. `progress`, at most once a second: how far it has got. `frames_done`
   never goes down, even when a hardware encoder that failed in its first
   second starts over in software.
3. `result`, last, when the file is written and has passed its checks.
   This is the run's document, and its `warnings` are the run's.

A run that fails ends instead with an envelope with `ok` false, an
`error` and no `result`, as every command's failure does; it may follow
`start` and `progress` lines, or be the only line. So a reader that
wants one document takes the last line, and one that follows progress
reads each line as it comes. A panic is that last line too. The lines
before the last have `ok` true and no warnings.

`start`:

| Field | Type | What |
|---|---|---|
| `event` | string | `start` |
| `output` | string | The file to write, as given to `-o` |
| `project` | string | The project file, as given |
| `preset` | string | The output's preset, such as `flat-16x9-1080` or `360-5760` |
| `size` | object | `width`, `height`: the picture's, the preset's or (with `--draft`) its draft's |
| `draft` | bool | `--draft` |
| `rate` | rational | The sequence's frame rate |
| `range` | object | `start`, `end` (times, in sequence time): the part exported, all of the sequence, `--range` or the sequence's saved In and Out |
| `frames` | integer | Frames the export writes: the range's length at the rate, rounded up |
| `duration` | time | `frames / rate` |
| `codec` | string | `h264`, `hevc` or `av1` |
| `quality` | string | `high`, `medium` or `small` |
| `encoder` | string | The encoder tried first, as FFmpeg names it (`hevc_vaapi`, `libx265`, ...) |
| `fallback` | object, or absent | The hardware encoder `auto` passed over without trying, and why: `from` (FFmpeg's name for it), `code` (`hw_unavailable`: no render node, or no such encoder in this FFmpeg; `hw_unsupported`: AV1 at a size VA-API would pad, one not a multiple of 64 wide and 16 high, such as 1920×1080, or any codec on an AMD GPU, whose VA-API encoders Spherecut leaves alone unless `SPHERECUT_VAAPI_ENCODE=1`, D81) and `reason` |
| `audio` | string | `copy`, `aac` or `none`, as asked |
| `motion_blur` | bool | Whether each frame is blurred over its shutter |

`progress`:

| Field | Type | What |
|---|---|---|
| `event` | string | `progress` |
| `frames_done` | integer | Frames given to the encoder so far (it muxes each soon after, a hardware encoder a GOP or so later): never fewer than the line before |
| `frames_total` | integer | As `start`'s `frames` |
| `fps` | number | Frames given to the encoder a second over the last two seconds; 0 until it can tell |
| `elapsed` | number | Seconds since the export started |
| `eta` | number, or null | Seconds left at `fps`; null until it can tell |
| `encoder` | string | The encoder now |
| `fallback` | object, or absent | The hardware encoder passed over, or left in its first second, with `code` `hw_unavailable`, `hw_unsupported` (it refused the job) or `hw_failed` (it failed on a frame) |
| `decode_fallback` | object, or absent | The hardware decode passed over or left (`from` `vaapi`, or `vulkan` for a camera's pair, whose path starts at Vulkan Video), with the same codes |
| `finishing` | object, or absent | The last pass, once it has started: `bytes_done` and `bytes_total` |

`result`:

| Field | Type | What |
|---|---|---|
| `event` | string | `result` |
| `output` | string | The file written, as given to `-o` |
| `frames` | integer | Frames in it |
| `duration` | time | `frames / rate` |
| `size` | object | `width`, `height` |
| `draft` | bool | `--draft` |
| `rate` | rational | The video's frame rate |
| `codec` | string | `h264`, `hevc` or `av1` |
| `encoder` | string | The encoder that wrote the video |
| `fallback` | object, or absent | As progress's |
| `decode` | object | `path` (`vaapi`, `vulkan` or `software`: where the last frame was decoded, lens 0's for a camera's pair, whose `fallback` is the first either lens made, its reason led by the lens's label; a camera's pair decodes on Vulkan Video where doctor's checks say it decodes the lenses' format) and, as progress's `decode_fallback`, `fallback` |
| `ten_bit` | bool | The video is 10-bit: a 10-bit source in HEVC or AV1, without `--eight-bit` |
| `audio` | object, or null | The audio track: `stream` (the source's, by FFmpeg's index), `encoder` (`aac`, or `copy` for the source's packets as they are), `codec` (FFmpeg's name for the track's codec: `aac`, or the copied one's such as `pcm_s16le`), `rate`, `channels`, `ambix` (first-order ambiX with an `SA3D` box) and `samples` (a channel's); null for none |
| `bytes` | integer | The file's size |
| `blur_capped` | integer | Frames whose motion blur needed more views than the cap of 64, and got 64 |
| `stabilize` | object, or absent | The clip's media's stabilisation as the export applied it (M4.8): frame's `stabilize` without `s_deg`, and `imu_time_s` null (no one frame's time); `frames_outside` is 0. Absent at Off and where it couldn't be applied (`not_stabilized` says why), so such a document is what M3 printed. Each output frame is turned by `S` at the clip time of the source frame it shows (a held or repeated frame keeps its `S`), every motion-blur view of it by the one `S` |
| `checks` | array | The checks the file passed before it was put in place, in order, each `name` and `found` (for people): `probe` (it opens), `layout` (the moov before the media data), `codec`, `size`, `frames`, `duration` (within a frame), `rate`, `color` (the video stream's range, matrix, primaries, transfer and chroma location, each as its encoder asked, failing closed on any the file doesn't report), then `st3d`, `sv3d` and `v1` for a 360 export or `spherical` (none) for a flat one, then `audio` and, for ambiX, `sa3d`; then what FFmpeg's own demuxer reads of the file's header: `ffmpeg_sphere` (its spherical side data: the whole sphere, equirect, mono, at no pose for 360, and none for flat), for ambiX `ffmpeg_ambix` (the layout "ambisonic 1"), and `ffmpeg_log` (no complaint of a spherical box in its log) |
| `stages` | object | Where the time went, in seconds of each stage's work over the try that made the file: `decode`, `render` (the upload and the draw), `readback` (the planes copied back from the GPU), `encode` (with the audio muxed between frames and the video encoder's flush) and `finish` (the audio's flush, the last pass and the checks). Decode, render and encode run at once, so the busiest of them sets the pace |
| `elapsed` | number | Seconds from start to finish |

`fallback`, `decode.fallback` and `decode_fallback` are absent when
nothing fell back, and `stabilize` when nothing was stabilised; the
other fields are there in every line of their event.

```sh
$ spherecut render trip.spherecut -o trip.mp4 --preset flat-16x9-1080 --json
{"schema":"spherecut.render/1","ok":true,"result":{"event":"start","output":"trip.mp4",...},"warnings":[]}
{"schema":"spherecut.render/1","ok":true,"result":{"event":"progress","frames_done":31,...},"warnings":[]}
{"schema":"spherecut.render/1","ok":true,"result":{"event":"result","output":"trip.mp4","frames":600,...},"warnings":[]}
```

## `spherecut call <TOOL> [<JSON>] [--read-root <DIR>]... [--image-dir <DIR>]`

Runs one of the tools `spherecut mcp` serves to agents (docs/agents.md),
with the same argument checks, roots and limits, and always prints JSON:
there is no `--json`. `<JSON>` is the tool's arguments as an agent sends
them, `{}` by default. `--read-root`, `--allow-write`, `--write-root`
and `--image-budget-kb` are mcp's.

```sh
$ spherecut call probe '{"files": ["grid-hevc10-2997.mp4"]}'
{"schema":"spherecut.call/1","ok":true,"result":{"complete":true,"files":[{"audio":"stereo, 48 kHz","bit_depth":10,"camera":null,"codec":"hevc","duration":{"exact":"1001/1000","seconds":1.001},"file":"grid-hevc10-2997.mp4","fps":29.97,"metadata":"spherical_v2","ok":true,"problems":[],"projection":"equirect","size":[1024,512]}],"warnings":[]},"warnings":[]}
```

`result` is exactly what an MCP client gets as the call's
`structuredContent` (or, for look, whose result carries an image and so
has none, as the JSON in its text), and `warnings` repeats the result's
own. The image an MCP client gets inline is written instead to a new
file in `--image-dir` (the temporary folder by default), named
`spherecut-look-<ms>-<n>.jpg` or `.png` and never replacing a file, and
`images` lists the files' paths; a result without images has no
`images`. An image that can't be written is the call's error, `internal`
with exit 1, and its message names the folder. look's `output` is another
thing: a file the tool itself writes, under a write root. A tool's
error is `error`, the object an MCP client gets under `error` in the
call's text: `code`, `argument` (the JSON path of the argument at
fault, or null), `message`, and `valid` and `next` when there is
something to say. Its codes are the agent tools' (docs/agents.md), not
this document's, except `usage` for arguments that aren't JSON or a root
that can't be used, and `cancelled`.

| Exit | When |
|---|---|
| 0 | The tool ran. A probe whose files failed still ran: each file's entry says so |
| 1 | The tool's error |
| 2 | Arguments that aren't JSON, an unknown tool, `bad_argument`, a root that can't be used |
| 3 | `no_gpu` |
| 4 | SIGINT: the call was cancelled (`cancelled`) |

## `spherecut --smoke <CLIP> --smoke-out <JSON>` (hidden; hw-test's)

The GUI with a script: it opens `CLIP` in a window of 1280 × 800 points
with the default settings and the overlay on (the stored settings and
layout are neither read nor written), waits for its first frame (for a
camera's file of two lenses, until nothing of the open is pending (the
project, where the file gets one), the pair is locked or refused, and
the picture that will play is painted: the pair stitched, or its lenses
with Raw lenses asked or a notice that says why), plays
it for `--smoke-seconds` (20 by default) or to its end, takes a
screenshot to `--smoke-screenshot <PNG>` if given (at most 960 pixels
wide, its aspect kept), writes one document to `JSON`, and closes. The
exit status is the GUI's: 0 when the document says `ok`, and otherwise
by its code (above). hw-test's `gui_smoke` runs it; the flags are hidden
from `--help`, and the schema may grow fields as the GUI does. Unlike
the commands, which refuse an existing output without `--overwrite`,
the smoke run replaces its document and screenshot (each written to a
temporary file and renamed over the old): they are hw-test's own
outputs, which `gui_smoke` clears before each run anyway.

With `--smoke-export <MP4>` (M2.7, DECISIONS D55) the run also exports
the first 2 s of the clip's trim (all of it when shorter), from the
project it opened, a `.spherecut` with its own trim, or the untitled
project the app made of a media file, whose trim is the whole file, to
`MP4` once the run has settled (its first second), through the export
window's own path: a camera's
file exports stitched through its project's rig (M3.11). The export
stands aside while the clip plays (D56), and once `--smoke-seconds`
have passed or the clip has ended the viewer stops and the run waits
for the export to end before writing its document, cancelling it once
60 s plus `--smoke-seconds` have passed since it started. An export
that fails or is cancelled doesn't fail the run: the document's
`export` says so, and `gui_smoke` judges it. `--smoke-export-preset
<NAME>` (a name as `render --preset` takes it, such as `360-7680`)
sets the project's output first, and `--smoke-export-blur` turns motion
blur on and keys a pan of 90° in yaw over the 2 s for it to sample, as
`gui_smoke`'s second and third runs do to measure the heaviest export
frames while the viewer plays (an 8K 360, and a 4K flat with blur; M2
plan amendment 2 item 22).

Three more flags (DECISIONS D40) let a run see the UI while decode
falls behind, which hw-test's `gui_decode_behind` judges.
`--smoke-decoder <DECODER>` (`auto`, `software`, `vaapi` or `vulkan`,
as frame's `--decoder`) plays on that decoder over the settings'
Automatic. `--smoke-decode-floor-ms <MS>` (1 to 500) lets each stream
the run opens hand out at most one decoded frame in that many
milliseconds, so that decode falls behind a clip whose frames come
faster. `--smoke-control-ui-waits`, the control, makes each pass of the
UI's logic wait, at most 250 ms, for the next decoded frame while the
clip plays, as a UI that waited on decode would: it breaks the rule
that the UI thread never waits (D34), on purpose and only here, and
each wait counts in `blocked_on_ui_thread`, in any build. The
document's `asked` says which of them the run had.

Two more (M3.10) are for a camera's file. `--smoke-raw-lenses` turns
View ▸ Raw lenses on from the run's first pass, so a pair the window
would stitch is shown as its lenses side by side: the run waits for
its lock as a stitched run does, and `stitched` is `false`. `--smoke-yaw
<DEG>` (a number of degrees, negative turning left, as frame's `--yaw`)
turns the view that many degrees in yaw before the run plays and before
anything is timed: one edit of the project's first view key, which the
run waits to see painted. With the lens at the centre of the default
view, a camera's seam lies 90° to either side, where no default view
shows it; `gui_smoke`'s stitched run asks for 90. A yaw the run can't
apply (no project, or a first key that aims at a target) is a warning in
the document's `warnings`, and the run goes on. `asked` says which of
them the run had too.

`--smoke-seam-drag <DEG>` (M3.13; a number of degrees, either way)
drags lens B at the seam as Alt-drag does in the viewer (M3 plan 13.4):
it presses where the viewer's centre, brought onto the seam, falls on
screen, once the run has played its first second, or as it begins to
play where `--smoke-seconds` leave less than that and the drag's 2 s;
moves along the seam on each UI pass, so that lens B's turn grows
evenly to `DEG` over 2 s, or over what is left of the run if less; and
releases at the whole turn, or as the run's seconds are up or the clip
ends, before the document is made: one undo step, "Drag lens B at the
seam". In a run of at least 3 s, as `gui_smoke`'s 20 s seam drag run
is, the drag's passes fall among those `settled` that the gates judge;
a shorter run's drag starts before them. The seam's point must be in
the view and seen by lens B, as it is with the view turned onto the
seam by `--smoke-yaw 90`, which `gui_smoke`'s seam drag run asks. A
drag the run can't make (the pair not shown stitched, no project, the
project's media no camera's pair of lenses, the view looking along the
seam's axis, the seam's point out of the view or not seen by lens B, a
number of the Stitch pane's being changed, the run ending before the
press, the drag let go before its release, or a release that records
no step) is a
warning in `warnings` in the yaw's words
(`--smoke-seam-drag <DEG>: not applied: <why>`), and the run goes on.
The document's `seam_drag` says what was asked and what was done.

`--smoke-exposure` (M3.17) asks for the camera's exposure analysis, the
Stitch pane's Auto, in the pass the run begins to play in. The analysis
stands aside while the viewer plays (M3 plan 13.5), so it is pending for
as long as the run plays, and the document's `analysis` says whether it
was. A file with no camera's pair is a warning in `warnings`
(`--smoke-exposure: not applied: no camera's pair to analyse`), and the
run goes on.

One more (M4.9) is for a camera's file with an IMU. `--smoke-stabilize
<MODE>` (`off`, `lock`, `follow` or `free`, as frame's `--stabilize`)
sets the media's stabilisation to that mode before the run plays, one
edit labelled with the pane's word as the Stabilize pane makes it
("Stabilize: Lock", "Stabilize: Follow heading"), waits for the
stabiliser (or its failure, a warning in the document's `warnings` in
`not_stabilized`'s words) before anything is timed, and checks each
drawn frame's view against `S` at the presented pair's own time. The
result's `stabilize` says what it found; a mode the run can't apply (no
project, or the project refused the edit) is a warning, and the run goes
on unturned, as it does when no stabiliser is made in time (the warning
"--smoke-stabilize <word>: no stabiliser within N s", `<word>` the
pane's).

A window the compositor doesn't draw (a locked or blanked screen, a
minimized window, another virtual terminal) has no UI passes, and the
run's own limits are checked in them. A watchdog thread ends such a
run: after 15 s with no UI pass it writes a `timed_out` document whose
message says how long after the window opened, in which phase, and
whether eframe's logic still ran (a hidden window) or not (a UI thread
stuck in presenting), then exits 1. Once the run's document is being
written it writes nothing, and exits 1 only if the process hasn't ended
15 s later.

The document has the envelope above, with the schema `spherecut.smoke/1`
and no `path` in its `error`. Its `result`:

| Field | What |
|---|---|
| `version`, `clip`, `seconds`, `played_s`, `ended` | The build, the clip, the seconds asked for and played, and whether the clip ended first |
| `asked` | What the run was asked to play with beside the clip (D40): `decoder` (`--smoke-decoder`'s value, or `null`), `decode_floor_ms` (`--smoke-decode-floor-ms`, or `null`) and `control_ui_waits` (whether `--smoke-control-ui-waits` was given); and for a camera's file (M3.10) `raw_lenses` (whether `--smoke-raw-lenses` was given) and `yaw` (`--smoke-yaw`'s degrees, or `null`) |
| `vaapi_drain` | The VA-API drain asked for (`SPHERECUT_VAAPI_DRAIN` in the README): `off`, `download` or `picture`. Always there, `download` by default (the variable unset or empty). It names the mode even where no decoder drains, as on software and Vulkan decode; `drain` then shows nothing drained, and its `unavailable` counts VA-API decoders that couldn't |
| `adapter` | `name`, `vendor`, `device`, `device_type`, `driver`, `driver_info` as wgpu has them, and `cpu` for lavapipe |
| `surface_format`, `scale`, `native_scale`, `window`, `viewer`, `refresh_hz` | The window surface's format, pixels a point and the window's own scale, the window's and the viewer's size in pixels, and the monitor's refresh rate (`null` when winit doesn't know it) |
| `stitched`, `raw_view`, `streams` | `stitched`: whether a camera's pair was shown stitched through its project's rig at every pass from the one the run began to play in to its last, so that a run whose lock was refused part way, or that fell back to the lenses, reads `false`. `raw_view`: whether the viewer showed the raw view at the run's end, each stream's picture flat. A stitched pair: `stitched` true, `raw_view` false; View ▸ Raw lenses (`--smoke-raw-lenses`), or a pair that couldn't be stitched (a notice says why): `stitched` false, `raw_view` true; a file of one equirect stream: both false. `streams`, one an open video stream: its `format` (as the overlay has it), `fps`, `decoder` (`software`, `vaapi` or `vulkan`), `fell_back_from`, `decode` (the Info pane's words) and `decode_ms`: that stream's own decode times in ms, as `recorded` (samples since the player started) and `p50`, `p95`, `p99` and `max` over the last 256 by the nearest rank, or `null` where it recorded none (the first two streams record them); `stages`' `decode` is every stream's together |
| `lock` | A camera pair's frame lock at the run's end (M3 plan section 9): `status` (`pending`, `locked` or `refused`) and `field`, why a lock was refused (what the lenses disagreed on, such as `stts`; `timing` for a track without MP4 tables, as a Matroska file's; `open`; or `slots`, below the slot floor), else `null`. `null` for streams not opened as a pair |
| `ui` | `frames` (UI passes) and `passes` (with those eframe ran hidden, without the UI), `expected` (`refresh_hz` × `played_s`, or the passes without a rate) and `presented` (frames over expected), the intervals' `p50`, `p95`, `p99` and `max` in ms, `hitches`, and `work`: each pass's own work as eframe counts it, without acquiring the surface, the submit and the present, as `samples`, `missed` (0), `p50`, `p95`, `p99` and `max` in ms |
| `frames` | Over the run: `shown`, every stream's frames shown (a locked pair's twice a pair); `dropped`, the frames passed over between two shown while playing beyond the presents' cadence, and `skipped`, those up to it, which a display slower than the clip passes over by design (the cadence is one fewer than the clip's frames in the median present interval, rounded up: 1 for 120 fps at 60 Hz, 0 at or below the present rate), each counted once a pair for a locked pair and once a stream otherwise, so that a locked pair's share dropped is `dropped` over `shown` / 2 + `dropped`, of pairs; `decode_dropped`, the frames each stream's decoder skipped to catch up with the clock, summed over the streams, a locked pair's too (each lens's decoder adds its own, where `dropped` counts once a pair); `unpaired` (presents at which the streams showed frames of different clip times, by their time tags, locked or not) and `pair_resyncs` (times a locked pair sought both lenses to the lens behind because no time both held lay ahead; M3 plan section 9; by the frame cache's own count as each pass reads it, so that one in the run's last 250 ms, before the player's counter has it, counts too); and `expected` (the streams' rates summed × `played_s`) |
| `settled` | The same after the run's first second, while the cache fills, as the playback benches count them: `from_s` and `to_s` (how far in it begins and ends), `ui` (`frames`, `passes`, `expected`, `presented`, the intervals' `p50`, `p95`, `p99` and `max`, and `work`: each pass's own work over the same stretch, as `ui`'s is counted, as `samples`, `missed`, `p50`, `p95`, `p99` and `max` in ms) and `frames` (`shown`, `dropped`, `skipped`, `decode_dropped`, `unpaired`, `pair_resyncs`, `expected`); `null` for a run that ended within its first second. `gui_smoke` judges these: the UI's share presented and its interval p99, the share dropped (of pairs for a locked pair; `skipped` isn't judged), and on the sync clip the A/V offset. On both X5 runs, the raw view and the stitched, it also judges the whole run's `lock` (`locked`), `unpaired` (0) and `pair_resyncs` (0); on the X5 stitched run, also `stitched`, the share presented at 99 % and the passes' own `work` at a p99 under one refresh period, the interval's left at every clip's 1.5 periods (D53) |
| `late` | The first 64 UI passes after the run's first second that came more than one and a half refresh periods after the pass before (none without `refresh_hz`), each with `at_s` (seconds into the run), `interval_ms`, `work_ms` (the pass before's own work, or null) and `slowest`: per stage by its name (`decode`, `download`, `drain`, `upload_cpu`, `upload_gpu`, `render_gpu`), the slowest sample recorded in between, for those that recorded one |
| `stages` | Per stage (`decode`, `download`, `convert`, `upload_cpu`, `upload_gpu`, `render_cpu`, `render_gpu`, `ui_frame`, `shown_interval`, `drain` (unless `SPHERECUT_VAAPI_DRAIN` is off, per frame a VA-API decoder hands out, how long it waited for its own pictures queued on the device since the frame before; samples only where a decoder drained, so none on software or Vulkan decode, on zero copy's exported frames unless `picture`, or with it off), and `pair_wait`: at each present while the clock runs and the pair is locked, how far the clock's time the present is for (its latency ahead, without the A/V offset) is past the end of the pair shown (its time plus its frame's duration), 0 while the pair's interval holds it; nothing is recorded while paused or for streams not locked): `samples`, `missed` (recorded but gone from the ring before the next pass read it), and `p50`, `p95`, `p99`, `max` in ms over the whole run, by the nearest rank |
| `drain` | Unless `vaapi_drain` is `off`, so by default, what the drains did over the run; where no decoder drains (software and Vulkan decode, zero copy's exported frames unless `picture`) it is there with `null` waits and zero counts. `waited_per_download`: of the frames that recorded a `drain` stage sample, how many of the decoder's surfaces their drains found not yet ready, as `p50` and `max` by the nearest rank (64 for 64 or more; `null` with no frame drained); `errors`, the `vaSyncSurface` calls that failed; `overflow`, surfaces a decoder forgot past the 64 it keeps; and `unavailable`, since the player started, the decoders opened on a VA-API device and asked to drain that found no `vaSyncSurface` in the process to call, and so drained nothing |
| `av` | How far the clock, at each present, is from the shown frame's interval (its time to the next frame's): 0 inside it, positive when the frame is late, negative when early. `median_ms` (signed), `p95_abs_ms` and `samples`; `null` with none |
| `audio` | `host`, `device`, `rate`, `latency_ms`, `underruns` and `on_system_clock`; `null` without an audio device |
| `cache`, `slots`, `memory` | The cache's `budget`, `bytes` and `frames`; the GPU slots `active` and `dead`; `rss`, `gpu_allocated` and `gpu_reserved` in bytes |
| `blocked_on_ui_thread` | Blocking calls on the UI thread: 0 unless something is wrong |
| `submit_gate` | What the submit gate (DECISIONS D41) held back since the device was made: `waits`, the submissions from other threads (decodes, copies, uploads, and the gate probe's jobs) that waited for the UI's present, and `longest_ms`, the longest wait |
| `probe` | Only with `SPHERECUT_GATE_PROBE` set (2 to 50 ms; README), the gate probe, a diagnostic of the VA-API copy path's stall: every `period_ms` a thread of its own waits at the submit gate, submits a clear of a 256-byte buffer on the viewer's queue and times it from the submit to wgpu's word that it is done (polled every millisecond). Of the jobs submitted while the run played: `n`, and their latencies' `p50`, `p99` and `max` in ms by the nearest rank (`null` with none); `over_8ms`, each job slower than 8 ms as `[t_s, ms]`, when it was submitted in seconds into the run (`late`'s `at_s`) and its latency, in the order submitted, the first 4000, with `over_8ms_dropped` counting the rest; and `unfinished`, jobs not done a second after the probe stopped |
| `screenshot`, `screenshot_size` | Where the PNG went and its size, or `null` when none was asked for or it couldn't be taken (a warning says why) |
| `stabilize` | With `--smoke-stabilize` (M4.9; absent without it): `mode` (`off`, `lock`, `follow` or `free`, as the project file names it), `applied` (whether a stabiliser was shown when the run began to play; always true at `off`, which needs none), `frames_checked` (drawn frames whose view was checked) and `frames_off` (those not turned by `S` at the presented frame's time: 0 unless something is wrong), and `why_not` (why the clip isn't stabilised, in `not_stabilized`'s words, or `null`) |
| `export` | With `--smoke-export`: `output`, `preset` (the one asked for, or `null` for the project's) and `motion_blur`, `ok` (the file whole and checked), `error` (or `null`), `frames`, `size` (`[width, height]`), `encoder`, `fallback` (the hardware encoder not used and why, or `null`), `elapsed_s`, `stages_s` (each stage's busy time in seconds: `decode`, `render`, `readback`, `encode`, `finish`), `blur_capped` (frames whose blur was capped, D49), `held` and `longest_hold_ms` (frames the export held for a UI pass, and the longest hold), and `while_running`: `settled`'s numbers over the time the export ran (`null` if it never started). `null` without the flag |
| `seam_drag` | With `--smoke-seam-drag`, whatever became of the drag: `asked_deg` (the degrees asked for), `turned_deg` (the angle between lens B's rotation in the tune before the press and in the project's tune after the release, read from the project, in degrees: 0 where nothing was recorded), `steps` (the undo steps the drag added: 1 once released, 0 for a drag the run couldn't make, which `warnings` says why) and `label` (the newest of them as the Edit menu names it, `Drag lens B at the seam`, or `null` with none). `null` without the flag |
| `analysis` | With `--smoke-exposure` (M3.17; absent without it): `pending_at_start` (the analysis was running as the run began to play), `pending_at_end` (it still was at the run's end) and `decoded` (the frames it had decoded by then, those it took before it saw the viewer play; `null` once it has ended) |

## `spherecut --timeline-proto [--proto-out <JSON>]` (hidden; hw-test's)

The toolkit check's timeline prototype (M2 plan section 12, DECISIONS
D53), on the device the viewer would take: a window of 1280 × 800
points with a seeded timeline of 500 clips on 6 tracks, each with its
own 160 × 90 thumbnail texture, a ruler, a playhead stepping at 30
fps, and an overlay of its UI times. Without `--proto-out` it stays
open for a person to drag, trim (an edge, rippling the clips after
it), scrub, zoom (Ctrl and the wheel, or a pinch) and pan. With it, a
script drives the window for `--proto-seconds` (20 by default), in
cycles of 12 s: a zoom from where it was to the whole timeline, to 2 s
on screen and to twelve times the whole; a drag of a clip across the
width and back; a ripple trim 200 points out and 300 back; and a pan
with the wheel. Then it takes a screenshot to `--proto-screenshot
<PNG>` if given (at most 960 pixels wide), writes the document, and
closes. `--proto-zoom <FACTOR>` (0.5 to 4, 1 by default) sets egui's
zoom, for other scales on a desktop at 1.0. The exit status is the
GUI's; the outputs are replaced as the smoke run's are.

The document has the envelope above, with the schema
`spherecut.timeline-proto/1`. Its `result`:

| Field | What |
|---|---|
| `version`, `seconds`, `played_s` | The build, the seconds asked for, and played from the script's first pass |
| `adapter`, `surface_format`, `window`, `refresh_hz` | As the smoke run's |
| `scale`, `native_scale`, `zoom` | Pixels a point, the window's own scale, and egui's zoom on it |
| `tracks`, `clips`, `textures` | 6, 500, and the thumbnails loaded (500) |
| `ui` | After the run's first second: `from_s`, `frames` (UI passes), `passes` (with those eframe ran without the UI), `expected` (`refresh_hz` × the seconds, or the passes without a rate), `presented` (frames over expected), `late` (intervals over one and a half refresh periods), and as `samples`, `missed`, `p50`, `p95`, `p99`, `max` in ms: `interval_ms` (one UI pass to the next), `work_ms` (each pass's own work, as eframe counts it, without the surface's acquire and present) and `build_ms` (building the timeline's UI, the prototype's own code) |
| `drawn` | The most in one pass of `clips`, `thumbnails`, `names` and `snap_lines` |
| `actions` | `moves`, `trims`, `scrubs`, `zoom_passes` and `pan_passes` (passes that zoomed or panned), and `snaps` (moves that came to snap) |
| `span_s` | The fewest and most seconds on screen |
| `blocked_on_ui_thread` | Blocking calls on the UI thread: 0 unless something is wrong |
| `screenshot`, `screenshot_size` | As the smoke run's |

## A usage error

```sh
$ spherecut probe --json
{"schema":"spherecut.probe/1","ok":false,"error":{"code":"usage","message":"the following required arguments were not provided:\n  <FILES>...\n\nUsage: spherecut probe --json <FILES>...\n\nFor more information, try '--help'."},"warnings":[]}
$ echo $?
2
```

The schema is the subcommand's when the first argument that isn't an
option names one (`probe`, `doctor`, `frame`, `render`, `call`), and
`spherecut/1` otherwise. `call`'s are JSON without `--json`.
frame's own usage errors, which clap can't find, are `usage` errors
with exit 2 too, under `spherecut.frame/1`, each message naming the
flag: a `--fov` past the projection's limit, a `--size` past the GPU's,
a `--stream` that isn't a video stream, `--reference` with `--filter
aniso`, `--zero-copy` with `--decoder software`, `--fov` or
`--morph-to` with `--projection equirect`, `--morph-to equirect`, and,
once probe has seen the file, `--lens`, `--seam`, `--geometry` or
`--stitch-distance` on a file that isn't a camera's pair.
`--json` counts only before a `--`: in `spherecut probe -- --json`,
`--json` is a file name. Without `--json`, a usage error is clap's text
on stderr, with exit 2.
