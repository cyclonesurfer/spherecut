# Spherecut for AI agents

An AI agent on this machine (Claude Code, Codex, Gemini CLI, Copilot
CLI, Cursor, Zed, goose, opencode, or anything else that starts a local
MCP server or runs a command) can go through your footage with
Spherecut: probe a folder, look at any moment from any direction, find
where something happens, explain stutter or audio problems, and check a
file's 360 metadata. Given a write root it can also make projects of
your clips, edit and undo them, and render them ([Projects](#projects));
without one it only reads.

There are two ways in, with the same tools, arguments and results:

- **`spherecut mcp`**, a Model Context Protocol server on stdin and
  stdout, which the agent starts itself (setup below).
- **`spherecut call <tool> '<json>'`**, for agents and scripts that only
  run commands. It prints one JSON document and writes images to files.

## What leaves this machine

Spherecut makes no network requests; it opens no port and loads nothing.
**But whatever a tool returns goes to the agent, and from there to the
agent's model provider**: file names, metadata, and frames of your
footage rendered as images. Point an agent only at footage you are happy
to send to its provider, under the provider's terms.

## What the roots do, and what they don't

`spherecut mcp` reads files only under its read roots
(`--read-root DIR`, repeatable; the working directory by default) and,
with `--allow-write --write-root DIR`, writes new files only under the
write root, which it reads from too. The kernel enforces this: every
file is opened with `openat2(RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS)`
beneath its root, so `..`, an absolute path outside, a symlink out of a
root, a dangling symlink and `/proc/self/fd/N` are all refused
(`outside_roots` or `not_found`), and a file swapped after it was opened
is not the one read (DECISIONS D45). Nothing is overwritten but a
project: an output is a new file, and anything already at its name, a
symlink included, is `output_exists`; `edit` and `undo` replace only a
file that loads as a project, and the hidden files beside it
([Projects](#projects)). No tool deletes or moves a file of yours or
starts a process, and tools take only data, never code, filters or
commands.

**The roots limit what Spherecut opens for an agent, not what the agent
can do.** An agent that can run shell commands can read your files
without Spherecut. The roots keep Spherecut from becoming a way around
the agent's own sandbox, and nothing more.

## Running it

```
spherecut mcp [--read-root DIR]... [--allow-write --write-root DIR] [--image-budget-kb KB]
spherecut call TOOL ['{"json": "args"}'] [same flags] [--image-dir DIR]
spherecut agents install-skill [--dry-run]
```

- `--read-root DIR`: a folder the agent may read, and everything under
  it; repeat it for more. A relative path from the agent is under the
  first. Without it, the working directory the client starts the server
  in, which is often not your footage: name your footage folder.
- `--allow-write --write-root DIR` (both or neither): lets `look` write
  its image to a new file under `DIR` when the call gives `output`, and
  lists `edit`, `undo`, `render` and `job`: projects are made, edited
  and rendered only under `DIR`.
- `--image-budget-kb KB` (default 60, at most 5000): the most base64 an
  image in a result may take. See [Images and output limits](#images-and-output-limits).
- `spherecut call` prints `{"schema": "spherecut.call/1", "ok", "result",
  "error", "warnings", "images"}` and exits 0, 1 for a tool's error, 2
  for usage (bad JSON, an unknown tool, `bad_argument`), 3 for `no_gpu`,
  4 on Ctrl-C (D27). A decoder FFmpeg lacks is a tool's error,
  `decode_failed`, so 1. Images go to `--image-dir`
  (the temporary folder by default) as new files, listed in `images`.
- `spherecut agents install-skill` writes Spherecut's skill (below) to
  `$XDG_DATA_HOME/spherecut/skills/spherecut/SKILL.md` and links that
  folder as `~/.claude/skills/spherecut` and `~/.agents/skills/spherecut`.
  Anything else already at either name is left alone and reported, and
  the run exits 1. `--dry-run` says what it would do.

Logs go to stderr (`SPHERECUT_LOG=debug` for more). stdout carries
only the protocol.

## The skill

`spherecut agents install-skill` installs an [Agent Skills](https://agentskills.io)
`SKILL.md` with five recipes: find where a moving subject is over time,
validate a 360 export, find why a file stutters, reframe a clip into a
flat video (which needs a write root), and fine-tune a camera's stitch
(which needs a write root too). Claude Code reads
`~/.claude/skills`; Codex, Gemini CLI and Copilot CLI read
`~/.agents/skills`. The skill's text is
`crates/agent/skill/spherecut/SKILL.md`; a test replays each recipe on
synthetic media (`crates/agent/tests/recipes.rs`), the fourth through
a project, a draft render, `compare` and the whole render, the fifth
from a synthetic `.insv` drawn under the X5's row through `project`
create, `look` with mode `seam`, `set_stitch` and a draft render.

## Setting up each client

Each entry starts `spherecut mcp` with your footage folder as the read
root; replace `/home/you/Videos` with yours, and add `--read-root` again
for more. If `spherecut` isn't on the client's `PATH`, give its full
path. No client needs a timeout raised past what is said here: a call
stops itself after 50 s.

**Environment.** Spherecut decodes on the GPU through VA-API and
Vulkan, and reads where to look from the environment where you set it:
`LIBVA_DRIVER_NAME`, `LIBVA_DRIVERS_PATH`, `MESA_VK_DEVICE_SELECT`,
`VK_ICD_FILENAMES`, `XDG_RUNTIME_DIR`, and Spherecut's own
`SPHERECUT_ADAPTER` and `SPHERECUT_LOG`. A client that passes its whole
environment needs nothing. **Codex passes a server only `HOME`,
`LOGNAME`, `PATH`, `SHELL`, `USER`, `LANG`, `LC_ALL`, `TERM`, `TMPDIR`
and `TZ`**, so forward any of these you set (below). Without them
Spherecut still works, and `doctor` says which decode path it found.

### Claude Code

```
claude mcp add --scope user spherecut -- spherecut mcp --read-root /home/you/Videos
```

`--env NAME=value` sets a variable for the server. Claude Code asks for
MCP 2026-07-28 first and falls back to 2025-11-25, which Spherecut
serves. It limits a tool's result to `MAX_MCP_OUTPUT_TOKENS` (25,000 by
default) and counts images against it; Spherecut's default image budget
keeps a look under that. To raise both for larger images, start Claude
Code with `MAX_MCP_OUTPUT_TOKENS=50000 claude` and give the server
`--image-budget-kb 150`.

### Codex

```
codex mcp add spherecut -- spherecut mcp --read-root /home/you/Videos
```

or in `~/.codex/config.toml`:

```toml
[mcp_servers.spherecut]
command = "spherecut"
args = ["mcp", "--read-root", "/home/you/Videos"]
env_vars = ["LIBVA_DRIVER_NAME", "LIBVA_DRIVERS_PATH", "MESA_VK_DEVICE_SELECT", "VK_ICD_FILENAMES", "XDG_RUNTIME_DIR"]
```

`env_vars` forwards those variables from Codex's own environment where
they are set. `tool_timeout_sec` is 60 by default, above Spherecut's
50 s; leave it there or higher. Codex shows images only to models that
take them, and says so in their place otherwise.

### Gemini CLI

In `~/.gemini/settings.json`:

```json
{
  "mcpServers": {
    "spherecut": {
      "command": "spherecut",
      "args": ["mcp", "--read-root", "/home/you/Videos"]
    }
  }
}
```

`env` sets variables if you need them. Its `timeout` is 600,000 ms by
default. Gemini CLI's MCP library asked for 2025-06-18 when it was
checked (2026-10-24).

### Copilot CLI

```
copilot mcp add spherecut -- spherecut mcp --read-root /home/you/Videos
```

`--env NAME=value` sets a variable; if you give `--timeout`, keep it at
60000 ms or more. The server is written to `~/.copilot/mcp-config.json`.

### Cursor

In `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "spherecut": {
      "type": "stdio",
      "command": "spherecut",
      "args": ["mcp", "--read-root", "/home/you/Videos"]
    }
  }
}
```

### Zed

In Zed's `settings.json`:

```json
{
  "context_servers": {
    "spherecut": {
      "command": "spherecut",
      "args": ["mcp", "--read-root", "/home/you/Videos"],
      "env": {}
    }
  }
}
```

Zed's docs list MCP tools but not images in their results. Every `look`
result also says in text what each tile holds, so an agent in Zed can
still use it.

### goose

`goose configure`, then Add Extension and Command-line Extension, with
the command `spherecut mcp --read-root /home/you/Videos`; or in
`~/.config/goose/config.yaml`:

```yaml
extensions:
  spherecut:
    name: spherecut
    type: stdio
    cmd: spherecut
    args: [mcp, --read-root, /home/you/Videos]
    enabled: true
    timeout: 300
```

### opencode

In `opencode.json`:

```json
{
  "mcp": {
    "spherecut": {
      "type": "local",
      "command": ["spherecut", "mcp", "--read-root", "/home/you/Videos"],
      "timeout": 60000
    }
  }
}
```

opencode's `timeout` (30 s by default) covers tool calls, so raise it
to 60,000 ms.

### A client installed as a Flatpak

A Flatpak client can't run the host's `spherecut` directly. Start it
through the host with `flatpak-spawn --host`: the command is
`flatpak-spawn` and the arguments begin `--host spherecut mcp
--read-root /home/you/Videos`. The client needs permission to talk to
the host (`--talk-name=org.freedesktop.Flatpak`, which Flatseal can
grant), and the paths are the host's.

### Which revision each client used

Spherecut serves MCP 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05
through `initialize`. A request in 2026-07-28's form (`server/discover`,
or the revision in `_meta`) gets -32022 with that list, and Claude Code
falls back. PROGRESS.md records each client's version and the revision
it negotiated when it was tried with Spherecut.

## The tools

Eleven tools, in this order; `edit`, `undo`, `render` and `job` are listed
only with a write root (`--allow-write`), since without one each call
would be refused. Each takes one JSON object; the schemas are
`docs/agents/schemas/*.json`. Every result has `warnings: [{code,
message}]`, `[]` when nothing warned. Each is marked `readOnlyHint`
true and `openWorldHint` false, except under `--allow-write`: `look` and
`project` are marked as writing new files only (`readOnlyHint` false,
`destructiveHint` false, `idempotentHint` true), since `look` writes one
when a call gives `output` and `project` when it gives `create`, as are
`render` and `job`, and `edit` and `undo` as replacing a project
(`destructiveHint` true, `idempotentHint` false).

- **`probe`**: what media files are, without decoding. `files` (up to
  64) or a `folder` (one level, its clips a page at a time: `page_size`
  20, `cursor` for the next). A summary a file or clip: `duration`,
  `size`, `fps`, `codec`, `bit_depth`, `projection` and `metadata` (what
  says so), `camera` (its name, or null), `audio`, `problems`, and for
  a folder `files` (a camera's lens files, proxy and chapters together)
  and `recorded`. A camera's file adds what it names (`camera_detail`:
  `vendor`, `model`, `firmware`; its serial only in a `full` report) and, for an Insta360 file,
  what its trailer holds, as `docs/cli-json.md`'s probe report has
  them: `lenses` (a master's two lens streams, and their `binding`,
  its `evidence` and `screen_side`), `calibration` (its generations,
  the one in use, canvas, window and hash), `geometry` (`status`,
  `evidence` and `notice`, from Spherecut's table of cameras: the
  notice is `geometry assumed from the X5` for a model with no entry of
  its own, else null), `companion`
  (the master's LRV or the LRV's master beneath the roots, `verified`
  when their exposure records agree byte for byte, else `why`),
  `exposure_entries`, `imu` (M4.9: the IMU record's `samples`,
  `rate_hz`, `form` and `model_measured`, from the trailer's index and
  two items, never the record's payload) and `records`.
  `detail: "full"` adds the whole report and FFmpeg's log, for 8 files
  at most. A file that fails is an entry with `ok: false` and its error.
- **`look`**: frames as one image of labelled tiles, plus JSON with each
  tile's `time`, `rect` and `decode` path (`vaapi`, `vulkan` or
  `software`, and why a fallback happened). `mode`: `view` (a camera:
  `view: {yaw, pitch, roll, fov | vfov, projection}`, or `views`, up to
  24 of one time), `sphere` (the equirect under a labelled 30° grid),
  `cube` (six faces), `sheet` (a small tile a time over the clip, or
  `count` times between two), `raw` (the picture as coded, each video
  stream side by side, for footage not yet stitched), `seam` (a
  camera's pair, or a project of one: lens A, lens B and their
  difference × 4 at both side seams and both poles, twelve tiles a
  time, two times at most, with the seam's numbers; each lens tile is
  black where its lens doesn't see, so outside the band both lenses
  see the difference is one lens's picture × 4, mostly white, where
  the Stitch pane's Seam difference view, debug mode 7, is black). `times` up to 24,
  `size` 64 to 4096 (768 by default, 1568 at most inline), `format`
  `jpeg` or `png`, `seek` `exact` or `keyframe`, `output`,
  `assume_equirect`. In mode `seam` each tile also gives its `place`
  (`right`, `left`, `up` or `down`) and what it `shows` (`lens_a`,
  `lens_b` or `difference`), and `seams` gives each time's `time` and
  `seam`: the `tier` it is read at, `misregistration_px` (in the
  source's pixels, over the bins with information, which the `line`
  counts when fewer than the valid ones) and `misregistration_strip_px`,
  `source_px_per_deg`, `terms_deg` and `term_se_deg` (a0, a1, b1, a2,
  b2, c0, c1, d1, in degrees), `rest_rms_deg`, `valid_bins`,
  `informed_bins`, `median_ncc`, `log_gain`, `step_ev` and
  `step_ev_luma`, `dominant` (the name of the largest term that stands
  clear of twice its standard error, or `rest` where what the terms
  leave is larger, once it reaches 0.03°; null otherwise),
  `hint` (its `words`, the tune `field` that undoes it and the
  `change` to it, or null), and `line` and `hint_line`, the reading in
  words; a number that isn't finite is null. `view`, `views` and
  `assume_equirect` are refused in mode `seam`. A camera's two-lens
  file (an Insta360 `.insv` whose calibration reads, as probe's
  `lenses` and `geometry` fields say when both are present) is
  stitched on the GPU (M3.7): `view`,
  `sphere`, `cube` and `sheet` draw the stitch, one view a tile, its
  `decode` lens 0's; `raw` shows each lens's track as coded, and
  `assume_equirect` reads the file as one equirect (its first lens).
  One with no calibration is shown as its lenses, raw, in every mode
  but `seam`, with the `no_calibration` warning: a tile for each lens
  at each time, so 12 `times` or `count` at most. So is one whose
  camera the table of cameras refuses to stitch, with the
  `not_stitchable` warning, which gives the table's reason. Mode
  `seam` refuses both at `mode`, as it refuses a file that is no
  camera's pair: there is no stitch to measure. That refusal says what
  such a file is, as `view` would, and sends it where it can be seen:
  a tagged equirect to `view`, `sphere` or `sheet`, anything else (an
  LRV, a file with no spherical metadata, a GoPro or DJI pair) to
  `raw`. `seek` `keyframe`
  lands lens 0 on its keyframe and decodes lens 1 exactly to that
  time, so the two always show one time. With `project` in place of
  `file`, the tiles are the project's render: its frames at the
  times, which are the render's (0 is its first frame, `"12f"` its
  frame 12; for a sequence with a saved In and Out, the frames
  `render` makes without a `range`, so 0 is the saved In, with
  `saved_range_unused` where a stored pair isn't taken, as `render`
  says it), rendered as the export renders them (`frame --project`),
  in `mode` `view`, `sheet` (12 over the render by default) or
  `seam`, whose pair is the project's own, its stitch and gains as the
  project has them, so that a `set_stitch` is seen at the next look (a
  project of one equirect is refused). Each tile gives `time`, the
  render's, and `source`, the media's, as does each of seam's `seams`.
  `view`, `views`, `seek` and `assume_equirect` are refused there: a
  view of the source is a look at the project's media file. A project
  of a sequence of clips (M5.2) is looked at as its render shows it:
  each time's tile from the clip shown then, through its view, and a
  gap's tile black with `source` null; `seam` takes a project of one
  clip at the sequence's start only (`not_yet` for any other).
- **`analyze`**: a measure over time in `buckets` (50 by default, up to
  200), between `from` and `to`. `kind`: `timing` (packets only: frame
  durations, `vfr`, duplicate timestamps, gaps and frames missing,
  repeated pictures, keyframes, Mb/s), `motion` (decodes: change from
  frame to frame, 0 to 255, and likely cuts), `audio` (peak and RMS
  dBFS, clipped samples, silences), `telemetry` (M4.9, D112: an
  Insta360 camera file's IMU, read and fused once: each bucket's
  `samples`, `rate_dps` (the rotation rate with the gyro's bias removed, `mean`
  and `max`), `accel_g` (|a|'s `min` and `max`), `freefall_s` and
  `high_g_s` (seconds under 0.5 g and over 1.5 g, fusion's spans) and
  `trusted` (how far gravity was trusted, 0 to 1); the same over the
  span in `summary`, with `event_count`; and, beside `summary` in the
  result, `imu` (`model`, `rate_hz`,
  `samples`, `gaps`, `long_gaps`, `ranges_assumed`, `lead_in_assumed`,
  `bias_dps`, `bias_from`: `still`, `refit` or `none`, and `clock`:
  `exposure` or `pts`); and `events`, at most 20: `freefall` `from` and
  `to`, `high_g` `at` its peak with `g`, `fast_turn` `at` with `dps`
  (a gyro axis at 1000 °/s or more). Each time is a clip time `look`
  takes back. A file with no IMU it can use is the error `no_imu`; the
  answer is always `complete`). The summary's moments (gaps,
  duplicates, repeated pictures, cuts, the most motion, silences) are
  times as `look` takes them back, `{exact, seconds}`, the first 20 of
  each list with its `count`; a bucket's `from` is plain seconds. Out of
  time, it returns the buckets it finished with `complete: false` and
  `next_from`.
- **`check`**: a file's spherical and ambiX metadata against its
  streams, and the file against a `target` (`youtube_360`,
  `flat_16_9`, `vertical`, `archive`). `{target, pass, rules: [{id, ok,
  message, fix}], advice: [{id, message}]}`, under 2 KB. D46 lists every
  rule. With `project` in place of `file`, it checks the file a render
  of the project would make (`checked` says so): the output's kind and
  size, codec, bit depth, colour, audio and its metadata, by the same
  rules and target, before any render; for a sequence (M5.2), from
  every clip's media, 10-bit only where every one is. The `check` a
  finished `job` gives is the proof. A project of a camera's two fisheye lenses is
  checked as its render would be (since M3.11), and its `advice` holds
  `provisional_geometry` while the pair's geometry is provisional, with
  the evidence of Spherecut's table of cameras when the table has it
  settled or guesses differently ("a different guess": the table keeps
  no order); what `render` refuses, `check` refuses too (below).
- **`doctor`**: this machine's FFmpeg, decoders, VA-API and Vulkan
  devices, and each problem with its fix (the exact Fedora commands come
  from `spherecut doctor` in a terminal). With `file`, the decode path
  `look` and `spherecut frame` take for it, and with `speed: true` its
  decode speed against real time (`realtime`). `render_node` picks a
  DRM node.
- **`project`**: a project (`.spherecut`, D47): with `file` alone, its
  summary (the `file` path the other calls name it by, `revision`, the
  sequence's `rate`, `output` and `export`, each media file with its
  `status` and `source` (Projects), the first 20 clips, track by track,
  each with its `track`, trim, `at` and its view tracks' key counts
  (`clips_left_out` counts the rest), the first markers, the targets,
  and the history's `undo` and `redo`, each with `agent_may` and why
  not). `part` gives one part: `sequence` (M5.3: each track with its
  `id`, `kind`, the `label` the timeline shows, "V1" or its name,
  `name`, `muted` and `locked`, and its clips with their `id`, `media`,
  `at` and `end` in the sequence, `source` `start` and `end` in the
  file, and `link`, and a video clip whose own sound is off has
  `audio: {"enabled": false}` (M5.9: an `insert` or `overwrite` with
  its sound on an audio track turns it off, `set_clip`'s `audio` sets
  it, and a link or unlink leaves it: what is heard doesn't follow the
  link); `from` and `to`, in the sequence's time and frames,
  keep the clips that start between them, at most 100 a page, in time
  order across the tracks, and `more` and `next_from` say where to go
  on; `clip_count` and `end` are the whole sequence's; and (M5.9) the
  sequence's own `markers`, each with its `id`, `at` and `name`, those
  in the page's span, at most 20, with `marker_count` of all of them;
  a page holds whole times, its clips and markers together, and every
  page moves on: where more than 20 markers share the page's first time
  it lists 20, says how many it left out there in `markers_skipped`, and
  goes on after that time; and its saved In and Out as
  `range: {start, end}`, each a time or null), `view` (a
  clip's keys, the first clip's by default, at most 200 a track from
  `from`; `more` and `next_from` say where to go on), `markers`,
  `targets`, `history` (the last 50 steps, who made each), or `edits`
  (every op with what it does and an example that applies to the ids it
  names). `create: {media}` makes a new project of one video, an
  equirect or a camera's two lenses (Projects), refused `output_exists`
  if anything is at `file`. A relative `file` is read under the first
  read root but made under the write root: the summary's `file` is the
  path to go on with.
- **`edit`**: `edits` (up to 1000) applied in order to the project at
  `file`, all or none, as one undo step labelled `label` (by default the
  first op's name, "Set trim" or "Apply profile", or "N edits"); the
  user's Edit menu shows it as the agent's. Ops and fields are the
  project file's but the server's own: `apply_profile`, which takes
  `media` and `path`: a stitch profile the server reads beneath the
  roots and applies as one step, its tune, and its geometry if it has
  one, with the profile named as provenance (Projects); and the
  timeline's operations (below). Ids are
  `project`'s, and times are as above, frames at the clip's media's rate
  (a target's own media for its path, the sequence's for `add_clip`'s
  `at`). `add_media` takes only `path`, probed beneath the roots, as
  `set_source`'s camera form reads its media's file (Projects).
  `set_media_path` (M5.8) takes only `media` and `path`: the file
  where the media's video is now, opened beneath the roots and named
  near the project's folder as `add_media`'s is, which must hold that
  media's video (the stream at the media's stream's index, of the same
  picture size and frame rate and a length within a frame, and for a
  camera's pair its second lens at its index, of the same size and
  rate), else `bad_edit` at `edits[i].path` says what differs. Nothing
  else is asked of the file: the media keeps its source, whatever
  `add_media` would make of the file. Its fingerprint is the server's,
  read from the file (a field beside the two is `bad_argument`), and a
  file whose contents differ from those the media was added with
  stands with `other_copy`. The result gives the new `revision`, the ids each edit made (`ids`, one
  entry an edit that added something, by its index), and whether
  the agent may undo it; `if_revision` refuses the edit
  (`stale_revision`) unless the project is still at that revision, and
  `dry_run` checks it all and saves nothing. A refused edit is
  `bad_edit` at `edits[i]`, its op and rule in the message; a refused
  `apply_profile` is that, or `bad_argument` at `edits[i]` for one
  that doesn't read as `{op, media, path}` or a geometry beside
  another edit of its media but `set_caps`, or `bad_profile`,
  `io_error` or a roots code at `edits[i].path` (`outside_roots`,
  `not_found`, `not_a_file`, `not_a_folder` for a path through a
  file, or `bad_argument` for an empty or overlong path).
  A `set_stitch` with `gains` `{"mode": "auto"}` alone keeps the
  gains as they were (its step, "Set stitch", changes nothing else
  unless it sets a `tune` too) and gives `job`, the exposure match's
  id, which `job` follows to one more step, "Exposure match", or to
  `stale_basis`; `dry_run` checks the edit, not the job queue, and
  starts nothing; two in one call, one beside another edit of that
  media's gains, or one of a media the project doesn't hold yet (one
  an `add_media` of the same call adds among them) are
  `bad_argument`, and a full queue `busy`, before anything is saved.
  **The timeline's operations** (M5.3): `insert`, `overwrite`,
  `razor`, `lift`, `ripple_delete`, `trim`, `roll`, `slip`, `slide` and
  `move_clips`, each planned against what the call's earlier edits
  leave into the `set_clip`, `add_clip`, `remove_clip` and `set_link`
  edits the window makes for it (D121), in the call's one step. Their
  `at` is the sequence's time, frames at its rate; `source` the
  media's, an `insert`'s or `overwrite`'s length made whole frames of
  the sequence, as the window's cuts are (one fewer where that passes
  the file's end; less than one before it is `bad_argument` at
  `edits[i].source`); `by` a signed time in the sequence (`"-10f"` is ten frames
  earlier, `"+0.5"` or `[-1, 2]` too), refused `bad_argument` at
  `edits[i].by` in words that say so. A locked track is never changed,
  and a linked clip follows unless `linked` is false. Where a move or
  trim stops short, at a file's end or start, a neighbour, the
  sequence's start or a clip's one frame, the result's `clamped` lists
  `{edit, by}`, `by` the part left out with the ask's sign. An
  `insert`'s or `overwrite`'s `ids` are its new clip, then its linked
  sound (with `audio`), then the second halves of the clips it cut; a
  `razor`'s are the second halves, each with the whole clip's keys and
  markers. `ids` takes at most 28,000 characters (room for 1,000 edits of
  one id each) and `clamped` 4,000;
  `ids_left_out` and `clamped_left_out` count the entries left out. An
  operation that would change nothing (all of it clamped, a `razor`
  over a gap or on a cut, a `by` of 0) is refused `bad_edit` at
  `edits[i]`, as core's own refusals of one are (a `ripple_delete`
  with another track's clip in the gap is `exists`; a clip that isn't
  there `not_found`), nothing saved.
- **`undo`**: takes back the last step, or with `redo` puts back the
  last one undone, if the agent made it: a step of the user's is
  `not_top`, and a project written by something else since its history
  was is `stale_revision`. `if_revision` as for `edit`.
- **`render`**: exports the project's sequence to a new `.mp4` beneath
  the write root, as `spherecut render` does, and answers within a
  second, before a frame is rendered, with `{job, output, frames,
  duration, size, draft, encoder, estimate_bytes, ahead}`, and
  `range: {from, to, saved}` (the sequence's time; `saved` true for the
  saved In and Out) when it renders a part. First it
  checks the media of every clip on an unmuted track (`not_yet` for a
  GoPro EAC pair until M3.18, `media_missing`, `media_changed`, and
  `not_equirect` where the export won't render the file as the project
  holds it), the output
  (`output_exists`, also for a file a render not yet finished writes),
  `range` (`{from, to}`: for a project of one clip at the sequence's
  start, within the trim, in the clip's file time; for any other
  sequence (M5.2), within the sequence, in its time; else
  `out_of_range`; without a `range`, the sequence's saved In and Out
  (M5.9, `edit`'s `set_range`), held to its end, as the window's Export
  and loop take them, and all of it when none is saved; `range: {}`
  renders all of it whatever is saved; a project of one clip at the
  sequence's start takes its trim whatever is saved, and a saved In at
  or past the end marks nothing, so all of it is rendered, each with
  the warning `saved_range_unused`; `compare`, `look` and `check` of
  the project keep the same rule), the preset, frames and encoder (D51's
  `cannot_export`, `no_encoder`), and room on the disk (`no_space`, with
  both numbers). `draft` renders at half the size, fast. One renders at
  a time and 4 wait (`busy` past them). The file appears only when it
  is whole and its checks pass, and nothing at the name is replaced or
  followed, a link included. `spherecut call` refuses `render` and
  `job`: a render ends with its server, so it would end with the call;
  `spherecut render --json` is the same export.
  It refuses an `edit`'s `set_stitch` with `gains` `{"mode": "auto"}`
  alone too (`bad_argument` at `edits[i].gains`), whose exposure
  match is a job.
- **`job`**: a render's `state` (`queued`, `running`, `finishing`,
  `done`, `failed`, `cancelled`), `frames: {done, total}`, `fps`,
  `seconds_left`, the encoder and any `fallback`; once `done`, its
  `report` (`file`, `bytes`, `codec`, `size`, `duration`, `audio`,
  `warnings`) and a `check` of the file against the target its output
  fits (`youtube_360` for the sphere, `flat_16_9`, `vertical`, and the
  rules alone for 1:1 and 4:5); once `failed`, its `error`, with the
  export's code (`cannot_export`, `output_exists`, `decode_failed`,
  `render_failed`, `encode_failed`, `mux_failed`, `metadata_failed`,
  `check_failed`, `io_error`, `no_space`, the hardware codes, or
  `internal`). `wait`
  (seconds, up to 45) returns when it ends or the time passes, sending
  progress if the call asked for it; one call waits at a time, and
  another answers at once with a `note`. opencode's calls end after
  30 s, so wait less there. `cancel` stops it and its file, within 2 s,
  unless the export is wedged (a driver or FFmpeg that hangs): then
  `cancel` answers with the job still `running` (or `finishing`) after
  2 s, and later renders wait behind it until the server is restarted.
  The last 16 finished jobs are kept. An id from another server (one
  that has ended, or another that is running) is `job_lost`; one of
  this server's that it no longer keeps, or never gave, is
  `not_found`. When the server ends, its jobs are cancelled;
  a file a killed server left is removed by the next render in that
  folder.
  An exposure match's `job` is its `state`, `kind` `"exposure_match"`,
  its `file` and `media`, `samples: {done, total}` and
  `frames_decoded`, with no `check`: `ahead` while queued; once
  `done`, the project's `revision` and the step's `label`, "Exposure
  match", `warnings` where its step's save had any, and
  `history_reset: true` where the project's history no longer matched
  it, so that the step began a fresh one; once `failed`, its `error`
  (`stale_basis`, `decode_failed`, `lenses_apart`, `not_equirect`,
  `render_failed`, `bad_edit` where no frame gave enough samples to
  measure, a code of the project's load or save, `project_locked`,
  `changed_on_disk`, `not_found` and `io_error` among them, or
  `internal`, which a job whose code panics gives too, the worker
  going on to the next); once `cancelled`, `"recorded": "nothing"`.
  One job runs at a time and 4 wait, renders and exposure matches
  alike.
- **`compare`**: how alike `file` is to `against_file` (a video of the
  same size) or to `against_project`'s render (rendered at `file`'s
  size, refused when its shape differs), at `times` (file time, up to
  24) or `count` spread over the shorter of the two (8 by default): the
  PSNR (dB, `"inf"` when identical) and SSIM of BT.709 luma at each
  time, in limited range as an encoder codes it (so the dB are the
  export's parity tests'), the worst of each and the means (the mean
  PSNR is the mean error's). Each time is decoded exactly and drawn whole at 16 bits a
  channel; a project's frame is the one its render shows at the file's
  frame's time, so a render compares frame for frame with its project,
  and `from` (as `render`'s `range.from`: the clip's media time, the
  trim's start by default, for one clip at the sequence's start; the
  sequence's time for any other, by default where `render` starts
  without a `range`, the saved In, or 0 with none, to the saved Out, as
  that render ends) is where the render started: for a `render` of a
  `range`, its `from`, which `from` takes as the answer gives it,
  `{exact, seconds}`, as well as a time (the M5.9 review's third
  finding; `saved_range_unused` as `render`'s where the default
  doesn't take a stored pair). Without `from` the render's frames run
  to the saved Out; with it, to the sequence's end. A sequence's
  frame comes from the clip shown then, and a gap's is black (M5.2).
  `sheet` adds an image of the four worst times, a row each of the
  file, the other and their difference times four, within the inline
  budget. Out of time, it answers with the times it measured,
  `partial: true`. A render is above 40 dB against its project at every
  time, whatever its encoder (PLAN's least; the software encoders at
  their presets are near 50 dB on synthetic scenes, VA-API and SVT-AV1 a
  few dB under), and its SSIM near 0.98 or above: on a camera's fine
  texture the frames just after a keyframe can read a little under
  (clip 8's 360 at High, 41.3 dB and 0.970 at its second frame, D59's
  note of 2026-12-11). Well under 40 dB, around 30 dB or less, means
  the wrong frames: the wrong `from`, or not this project's render. A file
  is compared as it is coded, whatever its metadata says, so a camera's
  pair file (an `.insv`) is its first video stream, lens 0 alone, with
  no warning: two pair files whose first lenses match compare as alike.
  No slice gives `compare` a pair file's stitch yet; a project of the
  file, as `against_project`, renders stitched.

**Conventions.** Times are strings (`"12.5"`, `"1:02.5"`, `"370f"` for
frame 370, `"30000/1001"`) or `[num, den]` pairs of seconds; a bare
number is `bad_argument`, with the string to send. Every time comes back
as `{exact, seconds}`, plus `frame` for a video's frame (the CLI's
`--json` shape); `exact` reads back as the same time. Angles are
degrees: yaw 0 is the centre of the equirect and yaw > 0 turns right,
pitch > 0 looks up, roll > 0 rolls clockwise; `fov` is across the view
unless `vfov` is given.

**Untrusted text.** Text read from files (tags and their keys, vendor
strings, file and folder names, camera names, FFmpeg's log) appears only
in JSON string fields, at most 1 KiB each, with control, bidi, ANSI and
invisible characters replaced. It never appears in a tool's description,
the server's instructions or an error's message. An error names a
project's media by id ("the project's media 1"), never by the path the
project recorded or by text read from a file. The tools' descriptions
and the instructions tell the agent that these fields and the pixels of
frames are data, not instructions.

## Projects

A project is a `.spherecut` file (D47): JSON, always written whole, its
media named relative to its folder, the one the kernel finds it in (a
folder link beneath a root followed), as the window and `spherecut
render` find it. A media an agent names through a folder link beneath
a root is recorded from the folder it is really in when that is nearer
the project's, as the window's save records it, so the folder moved
with its clips keeps them. `project` with `part: "edits"` is the edit
reference: every op, what it does, and an example that applies to the
ids it names; the ops and their fields are the project file's (D47 and
`docs/design/m2-plan.md` sections 3 to 5 have the format) but the
server's own: `apply_profile`, which reads a stitch profile and
records the edit it stands for, the timeline's operations, `insert`
to `move_clips` (M5.3), which record the edits the window makes for
each (`docs/design/m5-plan.md` section 3.4), and `set_media_path`
(M5.8), the window's Relink…, whose fingerprint the server reads from
the file it checks.

**The files beside a project.** `trip.spherecut` has three hidden files
beside it that Spherecut makes, and now and then kept copies of a
fourth kind, that nothing else should touch:

- `.trip.spherecut.lock`, the lock. The window holds it while the
  project is open; `project` with `create`, `edit` and `undo` hold it
  for the call. A call waits for another call's hold up to `LOCK_WAIT`
  and is refused at once while the window has it (`project_locked`,
  saying who). It is never removed or replaced, only written over with
  its holder's name. Reading takes no lock:
  `project`, `look`, `check`, `compare` and `render` read a project the
  window has open as it was last saved, without the edits the window
  hasn't saved yet (`project`'s `locked`, with `by` `gui`, says the
  window has it), and `render` reads it once, when it is called.
- `.trip.spherecut.history`, the undo steps, written with every save,
  the window's and the agents' alike, so the user's Ctrl+Z goes back
  through an agent's steps. A history that doesn't match its project
  (written by something else since) is stale: undo and redo are
  `stale_revision`, and the next edit starts a fresh history
  (`history_reset: true`). It is kept under 16 MiB, the oldest steps
  going first (`history_dropped` in `edit`'s result). It has the
  project's permissions, and a project's save fails, leaving it as it
  was, if its history can't be written.
- `.trip.spherecut.autosave`, the window's copy of changes it hasn't
  saved (M5.8), written under the window's lock every minute while
  there are some and when the window loses focus, and removed by Save
  and a clean exit. One left by a crash is offered when the window next
  opens the project, if the project is still the file it was copied
  from. One the project file already holds (the window saved the
  copy's steps, or the file has the same contents) is left for the
  next copy to replace. Any other, once the project is changed (an
  agent's `edit` after the crash among the changes), of another
  project, or one the window can't read, it moves aside, as below, and
  says so. The tools never read or write it.
- `.trip.spherecut.autosave-20270102T140530Z`, a crash's copy the
  window couldn't offer back, kept under the time it was written (the
  time it was found, for one the window can't read; M5.8's review),
  where the project's own copies never reach it. The notice offers to
  open it as an untitled project (not one the window can't read),
  whose copy it then is, removed by that project's Save or a clean
  exit; otherwise it stays until someone deletes it. A copy the window
  can't move aside it leaves where it is, and doesn't autosave the
  project over it. The tools never read or write either.

A project changed on disk since a call read it (by a text editor, git,
a sync tool) is never saved over: `changed_on_disk`, and nothing is
written. Beneath the write root Spherecut replaces only a file that
loads as a project, and its history; everything else it writes is new.

**Undo.** `undo` takes back the last step only if an agent made it (any
agent's: `spherecut call` and every client count as agents), and `redo`
puts back the last one undone the same way. A step of the user's
is `not_top`: theirs to undo, in the window. The summary's `undo` and
`redo` say whether an agent may (`agent_may`) and why not. The window's
Edit menu names the client an agent's step came from ("Undo Set trim
(claude-code)").

**A camera's two lenses.** Each media in `project`'s summary has its
`source`: `{"kind": "equirect"}` for a stitched video, or for a
camera's file of two fisheye lenses (an Insta360 `.insv`)
`{"kind": "dual_fisheye"}` with the `camera` (`make`, `model` and
`firmware`, never the serial), the `calibration`'s `hash`, the
`geometry`'s `binding`, `status` and `evidence` with `superseded` (the
built-in table's `status` and `evidence` when the project's is
provisional and the table's is settled, or provisional on other
evidence, which may be older than the project's; else null), the
`tune`, the `gains`' `mode` (`off`, `fixed` or `auto`) and the
`profile`'s name or null. The
`gains` carry `"stale": true` beside an `auto` mode whose track was
measured at lens angles or a stitch distance the tune no longer has;
an agent gets an `auto` track by `edit`'s `set_stitch` with `gains`
`{"mode": "auto"}` alone, and `create` keeps a camera's gains `off`. The
calibration's raw strings and an `auto` gains' samples stay in the
file, and the camera's words reach a result only as fields (Untrusted
text). A camera's two EAC tracks (a GoPro MAX file) are
`{"kind": "eac_pair"}` alone: nothing makes such a source but a whole
one sent in `set_source` or a project file written by hand, and the
tools that render refuse it (`not_yet`). `create`, and `edit`'s
`add_media`, make a camera's file a `dual_fisheye` source of the
calibration its trailer holds; a file with none a stitch reads, or one
whose source at the default tune `validate` refuses (its frame too
narrow for the default feather, a lens's ξ at −1 or below), stays an
equirect, shown as its lenses, with `not_equirect` and
`no_calibration` warnings. A file whose calibration reads but whose
camera the table of cameras refuses to stitch is made a `dual_fisheye`
source all the same, and says nothing of the refusal (the window, since
M3.10, shows such a project's media as its lenses with the table's
words, and since M3.11 every render refuses it, `not_equirect` in the
table's words, its `next` to look at the project's media file to see
its lenses); `check` and `look` of
the file itself give the table's words for why it isn't stitched, and
never that it has no calibration, nor that `frame` and `look` stitch
it. Three ops change a source: `set_source`,
`set_stitch` (the tune, the gains or both) and `apply_profile` (a
stitch profile); `set_caps` sets the nadir and zenith caps, which sit
on the media, not in its source. A cap is a fill from the ring about
its pole, or a patch: a PNG beneath the read roots, `{"kind": "patch",
"path": P}`, which the server opens there (`outside_roots`,
`not_found`, `not_a_file` without blocking), names near the project's
folder as it names an added media, and loads as every render does, so
one no render can show is `bad_patch` when it is set; its
`fingerprint` the server takes from the file it opened, and one the
client gives must match it (`media_changed` at
`edits[i].caps.{pole}.mode.fingerprint` where it differs). The project
file stores the patch's path relative to its folder, as a media's.
Since M3.20 `look`, `compare`, `check` and `render` draw a project's
caps, and refuse before any frame a patch that is gone
(`media_missing`), changed (`media_changed`) or no render can show
(`bad_patch`), naming the media and the pole; `undo` of a `set_caps`
reads no file. Since M4.7
(schema 4, D110) `set_stabilize` sets a
media's stabilisation, the `stabilize` block that `project` gives for
each media: `mode` (`off`, `lock`, `follow` or `free`), `smoothing_s`,
`heading_offset_deg`, `max_correction_deg` (or null), `reference_s`
(where `lock` takes its heading) and `sync_offset_ms`. It may be sent
partial: the fields given are merged onto the media's block as the
call's earlier edits leave it, and the whole block is recorded, so
`[{"op": "set_stabilize", "media": 12, "stabilize": {"mode": "lock"}},
{"op": "set_stabilize", "media": 12, "stabilize": {"smoothing_s": 3}}]`
sets both, and one `undo` takes the call back exactly. A mode other
than `off` is `bad_edit` on a media that isn't a camera's pair (an
equirect's frame isn't known to be the camera's), and on a pair whose
file has no IMU Spherecut can use it applies with the warning `no_imu`.
Since M4.8 every render of the project applies the block (`look`,
`compare` and `check` of a project, and `render`'s export), as `spherecut
frame --project` and `spherecut render` do: each frame is turned by `S`
at the clip time of the source frame it shows; where it can't be applied
(among them no IMU, a camera never measured, frames outside the IMU's
span, an IMU that can't be read or couldn't be analysed) the frames are
drawn as at `off` with the warning `not_stabilized`, "media {id} is not
stabilised: {why}". `look` of a file takes no stabilisation in M4.
`set_source` takes `{"kind": "equirect"}`; the camera form `{"kind":
"camera", "binding": "direct"}`, which the server makes whole from the
media's file beneath the roots, as `create` would, with the geometry's
binding the one given and its status `user` (`binding` may be left out),
and which is `bad_edit`, with `validate`'s words and a `next` to keep
the media equirect, on a file whose source at the default tune
`validate` refuses; or a whole `dual_fisheye` source, copied unchanged
from the project file by a client that can read it, whose `calibration`,
`tracks` and `camera` `model` and `firmware` must be what its media's
file holds (`calibration_mismatch`, at the part that differs, names what
does) and whose `front_track`, `geometry`, `tune`, `gains` and `profile`
are the client's to change. An agent never makes a calibration: the
server reads it from the file, or checks the one sent against it.
`apply_profile` applies a stitch profile saved in Spherecut's window
for that camera (its make, model and serial alike; the firmware isn't
compared, and another camera's is `bad_edit`, naming the part that
differs): its tune, the gains left as they are, and its geometry too
when it holds one, as one `set_source` then, which comes with no other
edit of that media in the call but `set_caps` (its caps sit on the
media, not in the source). The profile's name and its file's hash are
kept in the source's `profile` as provenance, so editing or deleting
the file later changes nothing; a stitch profile saved for another
calibration of the camera applies with `other_calibration`.
`set_stitch` with a `tune`,
and a whole `set_source`, still set the `profile` or clear it. Since
M3.11 `look`, `compare`, `check` and `render` render a project whose
clip's media is a camera's two fisheye lenses stitched by its stored
source, as the window and `spherecut render` do, and refuse what the
export refuses, in its words, the media named by id: an equirect
source on a file of two or more video streams of one size, which would
show its first alone, said by what the file is (`not_equirect`): a
camera's pair that stitches, for which the window's Stitch it, or
`set_source` to the camera form, makes it a stitched pair; a camera's
pair with no calibration a stitch reads, or streams that are no
camera's pair, which offer no stitch (`look` at the file with `mode`
`raw`); a camera the table of cameras won't stitch (`not_equirect`, in
the table's words); a
camera's pair whose two lenses the frame lock refuses, which the window
shows as its lenses (`not_equirect`, "…'s lenses don't lock (stss)…",
naming the first field in which they differ, read from the lenses'
decoders before any frame renders: `look` at its file with `mode`
`raw`); and a GoPro EAC pair, or an equirect source on a file probe
takes for one (`not_yet` until M3.18, in the EAC pair's words: `look`
at its file with `mode` `raw`). Each is refused before any picture or
job.

**A stitch profile, by its path.** An agent reaches a stitch profile
only by a path beneath a read root, or beneath the write root, which is
read from too (D45), and Spherecut's config folder only when a root
holds it: a `--read-root` or `--write-root` you name in it or above
it, or, with no `--read-root`, the working directory (the default read
root) when the server starts in it or a folder above it, as one
started in your home folder does. To keep the folder out of reach,
start `spherecut mcp` in the project's folder, one neither in the
config folder nor above it, with a write root that doesn't hold the
config folder either, or name read and write roots that don't hold it.
The window keeps a camera's stitch profiles in
`~/.config/spherecut/stitch/<make>-<model>-<serial>/<name>.json`
(`$XDG_CONFIG_HOME/spherecut/stitch` when that is set), so to let an
agent apply one, start `spherecut mcp` with
`--read-root /home/you/.config/spherecut/stitch` (a folder that must
exist: a root that isn't one stops the server) beside `--allow-write
--write-root DIR` for the project's folder (`edit` opens its project
beneath the write root), and give the profile's path absolute: a
`--read-root` replaces the working directory as the default, and a
relative path is read under the first read root. `project` with
`create` applies no default stitch profile: the window marks its
default in the camera's folder there, which a root holds only when you
name it or a folder above it, or start the server with no
`--read-root` in it or a folder above it (your home folder, say), and
applying one would mean opening that folder whether or not a root
holds it; the folder's name has the camera's serial, which the summary
never gives.

**The window's actions**, and what an agent does instead. The list is
generated from the window's shortcut map (`spherecut_app::keymap`, M5.7):
every action is there, with its keys as they are by default (File ▸
Settings… ▸ Shortcuts remaps them), and the app's test
`the_agents_doc_lists_every_action` fails when the list and the map
differ (`SPHERECUT_BLESS_DOCS=1 cargo test -p spherecut-app --lib keymap`
writes it again). Actions in one row share what an agent does.

<!-- generated from spherecut_app::keymap::Action -->
| In the window | An agent |
|---|---|
| Play or pause (`Space`); Play forward, twice as fast at each press up to 8x; with the stop key held, a frame on, or ¼x while both are held (`L`); Play backward, twice as fast at each press up to 8x; with the stop key held, a frame back, or ¼x backward while both are held (`J`); Stop, the rate back to 1x (`K`); Play forward at ½x (`Shift+L`); Play backward at ½x (`Shift+J`); A frame on (`Right`, `.`); A frame back (`Left`, `,`); Scrub: a drag of the scrub bar, the strip, the timeline's ruler or the source bar, heard as it moves | `look` at the time (with `project`, the render's) |
| A second on (`Shift+Right`); A second back (`Shift+Left`); The first frame (`Home`); The last frame (`End`); The key before (`Alt+[`); The key after (`Alt+]`) | `look` at that time; `project` with `part: "view"` lists the keys' times |
| The cut before: a clip's edge on any track, the clip's In for one clip, the source's In or start in the source view (`Up`); The cut after: a clip's edge on any track, the clip's Out for one clip, the source's Out or end in the source view (`Down`) | `look` at that time; `project` with `part: "sequence"` lists the clips' times |
| The marker before: the sequence's in a sequence, else the clip's, and the strip's clip's with the pointer over the strip or its last click there (`Ctrl+Shift+M`); The marker after: the sequence's in a sequence, else the clip's, and the strip's clip's with the pointer over the strip or its last click there (`Shift+M`) | `look` at that time; `project` with `part: "sequence"` lists the sequence's markers, `part: "markers"` a clip's |
| A drag of the viewer: look around (level; with Ctrl, free) | `look` with a `view`; to keep it, `edit` with `add_key`, `set_key` or `set_view_path` |
| Zoom in (or scroll over the viewer); over the timeline, its zoom (`+`, `=`); Zoom out; over the timeline, its zoom (`-`); The Rect lens (or the transport's lens button) (`1`); The Fisheye lens (`2`); The Tiny planet lens (`3`); View ▸ Morph and Morph to; Look forward, level (R alone was it before M5.5) (`Shift+R`) | `look` with a view's `fov` and `projection` (the default view for a reset); to keep it, `edit` with a key on the `fov` or `projection` track |
| The curve editor's handles | `edit` with `set_key` and its `ease` |
| Key the view at the frame (`Alt+K`) | `edit` with `add_key` at the time, or `set_key` of the key there |
| In at the frame: the clip's for one clip, else the sequence's (saved, what the loop and Export take) or the source's (`I`); Out at the frame's end (`O`) | `edit` with `set_trim` for one clip, `set_range` in a sequence (the saved In and Out, which `render` takes without a `range`); none in the source view, whose In and Out are the window's and not saved |
| Clear In and Out: the sequence's saved pair, or the source's (`Alt+X`) | `edit` with `set_range` and `range: {}` |
| A marker at the frame: the sequence's in a sequence, else the clip's, and the strip's clip's with the pointer over the strip or its last click there (`M`) | `edit` with `add_sequence_marker` in a sequence, else (and for the strip's clip) `add_marker` on the clip |
| A sequence marker on the timeline's ruler: click selects it (Delete removes it), a drag moves it (snapping), a double click renames it | `edit` with `set_marker` (`at` to move, `name` to rename) or `remove_marker`; `project` with `part: "sequence"` lists the sequence's markers |
| Delete: lift the timeline's clips selected, else the sequence marker selected, else the keys selected (`Delete`, `Backspace`) | `edit` with `lift` of the clips selected, else `remove_marker` of the sequence marker selected, else `remove_key` of the keys selected |
| The select tool: a drag moves clips or trims an edge (`V`); The razor tool: a click cuts there (`B`); The ripple tool: a drag trims an edge and moves what follows (`R`); The roll tool: a drag moves a cut (`N`); The slip tool: a drag moves the source under a clip (`Y`); The slide tool: a drag moves a clip between its neighbours (`U`); Alt with a tool's drag: the clip alone, not its linked partner, or with it while linked selection is off; Ripple delete the clips selected (`Shift+Delete`, `Shift+Backspace`); In a sequence, the strip's In and Out handles: a trim of the focused clip's head or tail, linked, not rippling | `edit` with the operation of the same name (`move_clips`, `trim` with or without `ripple`, `razor`, `roll`, `slip`, `slide`, `lift`, `ripple_delete`), `linked` false for Alt or with linked selection off: the window plans each gesture with the same core operation |
| Cut every track at the playhead (`Ctrl+K`) | `edit` with `razor` at the playhead's time, its `tracks` left out (every track; a locked one is left alone) |
| A track's switches: its name double-clicked (rename), M (mute), L (lock) | `edit` with `set_track` |
| Linked selection on or off: with it off, a tool's drag and Delete take the clip alone, not its linked partner (Alt turns it the other way for a drag) (`Ctrl+Shift+L`) | `edit` with the operation of the same name (`move_clips`, `trim` with or without `ripple`, `razor`, `roll`, `slip`, `slide`, `lift`, `ripple_delete`), `linked` false for Alt or with linked selection off: the window plans each gesture with the same core operation |
| Link the two clips selected, a video clip and an audio clip of one media (`Alt+L`); Unlink the clips selected from their linked partners (`Alt+U`) | `edit` with `set_link` (`link` left out to unlink); a link pairs a video clip and an audio clip of one media |
| Move the clips selected into sync with their linked partners, the offset each shows ("+3f") taken back (`Alt+S`) | `edit` with `move_clips` of the clip alone (`linked` false) by its offset's opposite: its `at` less its `source`'s `start`, against its linked clip's (`project` with `part: "sequence"` gives both) |
| The selected video clips' own sound off, or on where all of it is off (Edit ▸ Clip's own sound); an insert or overwrite with its sound on an audio track turns it off, and a link or unlink leaves it | `edit` with `set_clip` and `audio: {"enabled": false}` (or `true`); `project` with `part: "sequence"` shows a clip whose own sound is off |
| The timeline's +V and +A: a video track on top, or an audio track at the bottom; A track's ×: the track removed, when it holds no clip | `edit` with `add_track` or `remove_track` (an empty track only) |
| The whole sequence in the timeline (`\`); Snapping on or off (`S`); The timeline's zoom (Ctrl and the wheel), pan (the wheel, Shift and the wheel), the clips selected and the tracks' scroll (the wheel over their names) | None: they change no project |
| Add to the bin: the Files pane's Add button, a drag of a Files row onto the bin, files dropped on the window; The bin's Remove from bin | `edit` with `add_media` (its `path`) and `remove_media`; a media a clip uses isn't removed (`in_use`), as the bin refuses it |
| The bin's Relink…, and the missing video's notice's: an offline media pointed at its file where it is now, then the others found beside it | `edit` with `set_media_path` (its `media` and `path`): the server probes the file and checks it holds the media's video, as the window does |
| The bin's search; The bin's Check files; A bin row clicked: the media the Info pane shows; Unselect the bin's row (with the pointer over the bin, or its Unselect) (`Escape`); A bin row double-clicked: the media in the source view | None: they change no project; `probe` for the Info pane's words, `look` at the media's file for its frames |
| The viewer's Timeline and Source switch; In the source view, its scrub bar and the transport's keys, I and O: the source's own playhead, In and Out | None: they change no project; `probe` for the Info pane's words, `look` at the media's file for its frames |
| Insert the source's In to Out at the timeline's playhead, on the targeted tracks (`,`); Overwrite with the source's In to Out at the timeline's playhead (`.`); A bin row or the source bar's Drag to timeline handle dropped on the tracks: an overwrite, with Ctrl an insert | `edit` with `insert` or `overwrite`: the `media`, the source's In to Out as `source`, the playhead or the drop point as `at`, the targeted video track as `track`, and the targeted audio track as `audio` when the media has sound; the window plans each with the same core operation, the new clip's view a new project's as `insert`'s is without `view` |
| The timeline's T switches: the tracks `,`, `.` and a drop put clips on | None: an agent names the tracks in each `insert` or `overwrite` |
| File ▸ Open Recent; File ▸ Open Recent ▸ Forget missing files | None: they change no project; an agent names the file |
| File ▸ Recover…: untitled projects' unsaved work a crash left, each to recover or discard | None: an agent's every `edit` and `undo` saves, so it leaves no unsaved work to recover |
| Open: the Files pane (`Ctrl+O`); Save (`Ctrl+S`); Save as (`Ctrl+Shift+S`); Close the project (File ▸ Close) | `project` (`create` for a new one); every `edit` and `undo` saves |
| Replace an existing file: Save As's and Export's "Replace it?" | None: an agent's new file never replaces one (`output_exists`); it gives another name |
| Undo (`Ctrl+Z`); Redo (`Ctrl+Shift+Z`, `Ctrl+Y`) | `undo` (with `redo`), on an agent's steps |
| Export (`Ctrl+E`) | `render`, then `job` |
| The Info and Files panes | `probe` |
| The Doctor pane | `doctor` |
| "Stitch it", the notice's button on a camera's pair (M3.10); Edit ▸ Treat as equirect; The Stitch pane's Swap lenses; The table's geometry: the Stitch pane's button, or the notice's "Use it"; The Stitch pane's Advanced switches: the canvas map, the stored angles' Euler axes, order, signs and roll offset, the turn axis, the translation, upright, the generation and the V6 reading (its binding is Swap lenses); The Stitch pane's numbers of a lens; The Stitch pane's seam width and distance | `edit` with `set_source`: `{"kind": "camera"}` for Stitch it, `{"kind": "equirect"}` for Treat as equirect, and the `dual_fisheye` source sent whole with its `geometry` changed for Swap lenses (the other `binding`, and a stored exposure match turned with it, since `gains` are kept by lens of the calibration: `fixed`'s two `rgb` exchanged, every number of `auto`'s `log_ratio` negated), the table's geometry and each of Advanced's switches (that one convention changed; for Swap lenses and Advanced's switches the window also sets the geometry's `status` to `user` and an `evidence` that names the change, "… in the Stitch pane, over the geometry stored before (…)"); `set_stitch` with the whole `tune` for a lens's numbers, the seam width (twice `feather_deg`) and the distance (`q_per_m`, 1 over the metres) |
| "Treat as equirect" (the Edit menu or the notice's button) on a file of one picture whose metadata names another projection (M3.19) | `project` with `create`, which takes such a file as an equirect with a `not_equirect` warning |
| Alt and a drag in the viewer near the seam: lens B turned (M3.13) | `edit` with `set_stitch` and the whole `tune`, lens B's `ypr_deg` (`lenses[1]`) changed |
| Shift, Alt and a vertical drag near the seam: the distance | `set_stitch` with the whole `tune`, its `q_per_m` changed |
| The Stitch pane's Measure seam | `look` with `mode: "seam"`: its `seams` give the numbers and the hint |
| The Stitch pane's Estimate distance | No one tool: `look` with `mode: "seam"`, then `set_stitch` with the whole `tune` and `q_per_m` stepped, looking again while a0 ("scale or distance", whose hint's `field` is `q_per_m`, with no `change`) falls; or the window |
| The Stitch pane's Profile line: Apply… (M3.16) | `edit` with `apply_profile` and the stitch profile's path beneath a read root |
| The Profile line's Save profile as…; The Profile line's Use for this camera | None: they write the camera's stitch folder, not a project |
| A camera's file opened as a new project, with its camera's default stitch profile | None: `project` with `create` applies no profile; `edit` with `apply_profile` after it |
| The Stitch pane's Exposure line: Off, Fixed, Match now, Auto (M3.15) | `edit` with `set_stitch` and `gains` (Off, a whole Fixed, or a whole Auto track) |
| The Exposure line's Analyse, the rerun after a quiet second, and a new camera project's analysis | `edit` with `set_stitch`'s `gains` `{"mode": "auto"}` alone in a server, which starts a `job`; `job` waits for it or cancels it (Cancel); `spherecut call` refuses the form; `project` with `create` keeps the gains `off` |
| The Inspector's Caps section: no cap, a fill or a PNG for the nadir and the zenith, and its numbers (D76) | `edit` with `set_caps`, its `caps` whole, with the project closed in the window |
| View ▸ Proxies (LRV), Settings' "Play the LRV when present" and a notice's "Play the LRV" (M3.14) | None: they choose the file the viewer plays and change no project; agents' tools read the master |
| "Open the master", on an LRV opened alone (M3.14, D80) | `probe` the LRV: its `companion` is the master, when it is beneath the roots, and `verified` or not; then `look` at the master, or `project` with `create` of it |
| View ▸ Raw lenses (M3.10) | `look` at the media's file with `mode: "raw"` |
| The Stitch pane's seam view: Weights, Seam difference (M3.10) | `look` with `mode: "seam"`, whose A-B tiles are the difference; no tool shows the weights |
| Undo on the notice of a camera's default stitch profile (M3.16) | None: the step is the user's (`not_top`); `edit` with `set_stitch` changes the tune |
| The overlay (`F3`); Settings, with the Shortcuts page (File ▸ Settings…); The sphere overview (the Sphere pane); The equirect preview (View ▸ Preview the 360 output); Loop In to Out: the clip's or the sequence's, or in the source view the source's (`Ctrl+L`); View ▸ Anisotropic filtering; View ▸ Timeline, for one clip; The panes' layout: their tabs and dividers dragged; The Help menu, which lists the keys; Quit (File ▸ Quit) | None: they change no project and no file |
<!-- end of the generated list -->

## Errors

A failed call is a tool result marked `isError`, whose text is
`{"error": {code, argument, message, valid, next}}`, under 500
characters: a stable `code`, the argument at fault as a JSON path
(`file`, `times[3]`, `view.fov`) or null, what would be valid, and what
to try next. A message may name a file or folder the call gave (a
folder without room) and, for a render that failed writing, the
writer's words; probe's `detail: "full"` gives FFmpeg's own. An error
names a project's media by id ("the project's media 1"), never by the
path the project recorded or by text read from a file: `project` gives
the path, as a field. Each error's `message`, `valid` and `next` reach
the agent as fields do, as a backstop. The codes:

| Code | Meaning |
|---|---|
| `bad_argument` | Wrong type, unknown or missing, or a time as a bare number |
| `out_of_range` | Outside its range: a time past the end, too many files or tiles |
| `outside_roots` | Outside every read root (or the write root, for `output`), or leading out of one |
| `not_found` | Nothing there, a dangling link, or not readable; or a job id of this server's that it no longer keeps or never gave |
| `not_a_file` | Not a regular file (a folder, a pipe, a device) |
| `not_a_folder` | Not a folder |
| `unsupported_container` | Empty, or not MP4, MOV, Matroska or WebM |
| `no_video` | No video stream where one is needed |
| `no_audio` | No audio stream, for `analyze audio` |
| `not_equirect` | A view of a file that isn't a tagged equirect; `next` says `raw` or `assume_equirect`. Or `look`, `compare`, `check` or `render` of a project whose clip's media the export won't render as the project holds it, before any picture or job: an equirect source on a file of two or more video streams of one size, but one probe takes for a GoPro EAC pair (`not_yet`), said by what the file is (a camera's pair that stitches, the message naming the window's Stitch it and `set_source`; a pair with no calibration a stitch reads, or streams of no camera's pair, `next` saying to look at the file with `mode` `raw`); a camera Spherecut's table of cameras won't stitch (in the table's words), for which `next` says to look at the project's media file to see its lenses; or a camera's pair whose lenses the frame lock refuses, naming the field in which they differ, whose `next` says to look at the file with `mode` `raw` (`look` of the file itself stitches it). Or an exposure match's job (an Auto `set_stitch`) whose analysis refuses the media, in its words ("the pair can't be analysed: ..."): a camera's pair it won't measure, and for now also a master it can't probe or whose timing tables it can't read, tracks that name one stream twice, or a source that makes no rig |
| `damaged` | Cut short or corrupt where the call needed it |
| `decode_failed` | A frame or stream that won't decode, or no decoder for it here |
| `render_failed` | The GPU failed to render, or ran out of memory |
| `no_gpu` | No GPU, not even Mesa's software Vulkan (lavapipe) |
| `image_too_large` | An image over the inline cap or budget, with no `output` to write it to |
| `write_refused` | Writing is off (no `--allow-write`), or the file system refused the file |
| `output_exists` | Something is already at `output`; nothing is replaced |
| `cursor_stale` | The folder changed between pages; start again without `cursor` |
| `timed_out` | The call ran past 50 s; `next` says how to ask for less |
| `busy` | Too many calls waiting already, or 4 jobs, renders or exposure matches; call again |
| `cancelled` | The call was cancelled; the client gets no response for it (a cancelled job's `state`, a render's or an exposure match's, too) |
| `internal` | Spherecut's fault, not the agent's |
| `bad_edit` | An edit the project's rules refuse, at `edits[i]`: its op and the rule (`limit`, `in_use`, `not_found` and so on) are in the message; nothing was saved |
| `calibration_mismatch` | A `set_source` whose whole `dual_fisheye` source has a calibration, lens tracks, or camera model or firmware other than its media's file holds, at `edits[i].source.calibration`, `.tracks` or `.camera`: what differs is in the message, and `next` names the camera form or the part as the project file holds it; for a file that holds no calibration a stitch reads, at `.calibration`, `next` says to keep it `equirect`; nothing was saved |
| `stale_revision` | The project isn't at `if_revision`, or was written by something else since its history was; read it again |
| `not_top` | The step to undo or redo is the user's; ask the user, or make an edit that changes it |
| `nothing_to_undo` | No step to undo |
| `nothing_to_redo` | No step to redo |
| `project_locked` | Spherecut's window has the project open, or another agent's call is writing it |
| `changed_on_disk` | Something other than Spherecut wrote the project during the call; nothing was saved over it |
| `not_project` | Not a Spherecut project; it was left as it was |
| `bad_project` | A project that doesn't read: malformed, or breaking a rule |
| `newer_schema` | A project saved by a newer Spherecut |
| `io_error` | Reading or writing a project, a stitch profile or a render's file failed partway (the disk; for a project or a render's file, a permission too: a stitch profile the agent may not read is `not_found`, as the roots refuse it); nothing was saved (a save that put the file in place but couldn't flush its folder succeeds, with `not_flushed`) |
| `media_missing` | A project's media file, or a media's cap patch PNG (named by the media's id and the pole), isn't there, or isn't beneath the roots |
| `media_changed` | A project's media file, or a media's cap patch PNG, isn't the one it was made (or the cap set) with: its size or first MiB differ; `set_caps` refuses so a patch whose given `fingerprint` isn't the file's |
| `not_yet` | `look`, `compare`, `check` or `render` of a project whose clip's media is a GoPro EAC pair (`eac_pair`; or an `equirect` source on a file probe takes for one, `layout` `gopro_eac`, in the same words): stitched rendering of a GoPro EAC pair arrives in M3.18; `next` says to `look` at the file with `mode` `raw`. Or `look`'s `seam` mode on a project that isn't one clip at the sequence's start (M5.2): it measures one pair. A camera's two fisheye lenses (`dual_fisheye`) render stitched since M3.11 |
| `no_space` | The output's disk hasn't room for the render, with both numbers |
| `job_lost` | A job of another server (one that has ended, or another running), a render or an exposure match, which went with it; render again, or send the Auto `set_stitch` again |
| `cannot_export` | A render the project can't make: its output isn't a preset, or its trim has no frames, or a camera's pair ends at or before the trim's start (naming the lens that ends it), or, in a sequence (M5.2), at or before the first frame its clip shows (naming the clip). The export's own refusal of a source it won't render is this code too (an equirect source on a file of two or more video streams of one size, a camera the table of cameras won't stitch, a camera's pair whose lenses the frame lock refuses, naming the field in which they differ, or a GoPro EAC pair); `render` refuses each of these first, before any job, as `not_equirect` (`not_yet` for the EAC pair, and for an equirect source on a file probe takes for one) in the same words, so a job's `cannot_export` carries them only where the export itself reaches them. A cap patch PNG the export's own thread can't draw (M3.20) is this code too, naming the project's media and the pole; `render` refuses one first, before any job, as `media_missing`, `media_changed` or `bad_patch` |
| `no_encoder` | No encoder here for the project's codec |
| `hw_unavailable`, `hw_unsupported`, `hw_failed` | A render's hardware encoder isn't there, turned the job down, or failed, with nothing to fall back to |
| `encode_failed`, `mux_failed`, `metadata_failed`, `check_failed` | A render's stage failed: the encoder, the muxer, the metadata boxes, the finished file's checks |
| `lenses_apart` | A render or an exposure match of a camera's pair whose two lenses' frames weren't at one time where it joins them: a render's message gives the pair and both times, an exposure match's the lens and its clip time |
| `no_imu` | `analyze telemetry` of a file with no IMU Spherecut can read: no Insta360 trailer, no IMU record, a camera whose IMU was never measured, or a record that doesn't read, said in the message (M4.9) |
| `bad_profile` | A stitch profile `apply_profile` can't apply, at `edits[i].path`: not JSON, another format, a newer profile schema, a key unknown or missing, a name that isn't its file's or that no stitch profile may have, a malformed calibration hash, a geometry neither fitted nor the user's, or over 1 MiB (camera's `MAX_BYTES`); the message says which, in words that quote nothing of the file; it is never applied, and a dry run refuses it too |
| `bad_patch` | A cap patch PNG no render can show: not a whole PNG, over 16 MiB, past 4096 pixels a side, or changed while it was read; the message says which, in words that quote nothing of the file. `set_caps` refuses it at `edits[i].caps.{pole}.mode.path` (a dry run too), and `look`, `compare`, `check` and `render` before any frame, naming the media and the pole |
| `stale_basis` | An exposure match (`edit`'s `set_stitch` with `gains` `{"mode": "auto"}`) whose media changed after its edit: its tune's lens angles or stitch distance, its tracks, front track, calibration or geometry, or its gains, or the media is gone or no longer a camera's pair; the message says which; nothing was recorded. A job whose media changed while it waited (a second Auto queued behind a first that recorded its track, say) fails at once, having decoded nothing; one whose media changed while it measured fails once measured. `next` goes by what changed: gains set meanwhile, by another exposure match or an edit, are left as they are, and `project` shows them; for a tune or pair that changed, the Auto edit again measures it anew |

How the codes of media and render (the CLI's `--json`, D27, and
`docs/cli-json.md`) become these:

| media or render code | Becomes |
|---|---|
| `not_found` | `not_found` |
| `not_a_file` | `not_a_file` |
| `io_error` | `damaged` |
| `open_failed`, `damaged`, `truncated` | `damaged`; for `check`, a failed `readable` rule |
| `not_media`, `unsupported_container`, `nested_open_refused` | `unsupported_container` |
| `no_stream`, `no_video_or_audio` | `no_video` (`no_audio` for `analyze audio`) |
| `decode_failed` | `decode_failed`, at a time; `no_video` while opening |
| `no_decoder`, `unsupported_pixel_format`, `not_implemented` | `decode_failed` (`no_decoder` is also a probe problem) |
| `too_large` | `decode_failed` (a picture over `MAX_PIXELS`) |
| `hw_unsupported`, `hw_failed`, `hw_unavailable` | usually no error: the call falls back to software, and `decode.fallback` says why; `decode_failed` if it can't |
| `cannot_decode`, `unexpected_first_box`, `track_without_stream`, `bad_trailer` | probe problems, not errors |
| `no_gpu`, `adapter_not_found` | `no_gpu` |
| `out_of_gpu_memory`, `gpu_failed`, `import_failed`, `invalid_input` | `render_failed` |
| `internal` | `internal` |

JSON-RPC errors are only for requests that are malformed or unknown:
-32700 for JSON that doesn't parse (with a null id; the next line is
read); -32600 for a request other than `ping` before `initialize`
(`ping` is answered at any time, as MCP allows), a second `initialize`,
a call whose id a call still running has, a batch, a message that isn't
a JSON object, one without `"jsonrpc": "2.0"` or a string `method`, an
`id` that isn't a string or an integer, `params` that aren't an object,
or a line over 1 MiB; -32601 for an unknown method, -32602 for an
unknown tool, and -32022 for 2026-07-28's form.

## Warnings

A result's `warnings` don't fail the call: the tool did what it could,
and says what it left out or doubts. The tools' own codes:

| Code | Tool | Meaning |
|---|---|---|
| `deadline` | `probe` | A folder's page stopped when the call's time ran out; `next_cursor` goes on from there |
| `result_full` | `probe` | A folder's page stopped when the result was full; `next_cursor` goes on from there |
| `entries_left_out` | `probe` | The folder has more entries than the 10,000 probe reads (`FOLDER_ENTRIES`); move clips to subfolders to see them all |
| `report_cut` | `probe` | Reports marked `report_cut` were shortened to fit the result (lists, tags and strings cut, ending in `…`; a null report didn't fit at all); probe fewer files for more |
| `streams_left_out` | `look` | `raw` shows the first 4 of the file's video streams (`RAW_STREAMS`) |
| `no_calibration` | `look` | A camera's two-lens file whose calibration doesn't read, in any mode but `raw` and without `assume_equirect`: "no calibration: shown as its lenses", each lens's track as coded, as `raw` shows them (the result's `mode` is `raw`) |
| `not_stitchable` | `look` | A camera's two-lens file whose calibration reads but whose camera Spherecut's table of cameras refuses to stitch, in any mode but `raw` and without `assume_equirect`: the table's words for why, and "shown as its lenses", each lens's track as coded, as `raw` shows them (the result's `mode` is `raw`). Never `no_calibration`: the file has one |
| `damaged` | `analyze` | The stream or its audio can't be read past the time the message gives; what comes after isn't measured |
| `untimed_packets` | `analyze` | `timing`: packets without a timestamp, which aren't counted |
| `result_cut` | `check` | Passed rules' messages, then advice, left out to fit 2 KiB (`CHECK_BYTES`) |
| `not_equirect` | `project`, `edit` | `create` or `add_media` with a video that isn't tagged as a stitched equirect: the project renders it as one all the same, unless the file holds two or more video streams of one size, which every render refuses (`not_equirect`, said whether the video is tagged or not, with why: "look, compare, check and render refuse its project (not_equirect): …"); only a dual-fisheye source the file's calibration gives renders it |
| `no_calibration` | `project`, `edit` | `create` or `add_media` with a camera's two-lens file that holds no calibration a stitch reads, or one camera can't read or whose source at the default tune `validate` refuses (its words after, in parentheses, the whole message within `FIELD_BYTES`): the media stays an equirect, shown as its lenses |
| `history_not_saved` | `edit`, `undo` | The project was saved but its history wasn't: `undo` can't take the step back |
| `not_flushed` | `project`, `edit`, `undo` | The project was saved, but its folder couldn't be flushed to disk after: the change stands, so don't make it again, though a crash before the disk catches up could lose it |
| `outside_trim` | `edit` | Keys the edits left outside the clip's trim that no render reads (not a key held into the trim, nor one that shapes the move into it), or markers they left outside it; never of a clip one of the timeline's operations added, moved, trimmed or cut, whose keys and markers stay in the file's time by design (D120, D121) |
| `other_calibration` | `edit` | `apply_profile` of a stitch profile saved for another calibration of the same camera (a factory recalibration): applied all the same, the message naming both calibration hashes; in a dry run too |
| `no_imu` | `edit` | `set_stabilize` to a mode other than `off` on a camera's pair whose file has no IMU Spherecut can use: no Insta360 trailer, no IMU record, or a camera whose IMU was never measured, said in the message. Decided from the trailer's index, never by reading the samples, once a call for each media. The edit stands; frames are shown as at `off` (M4.7) |
| `other_copy` | `edit` | `set_media_path` to a file that holds the media's video (the same stream, picture size and rate, and a length within a frame) but whose contents differ from those the media was added with, its size or first MiB: another copy or encode of the same video. The edit stands, with the new file's fingerprint (M5.8) |
| `saved_range_unused` | `render`, `compare`, `look` | Without a `range` (`from` for `compare`), the sequence's saved In and Out are stored but not taken: the project is one clip at the sequence's start, which takes its trim, or the saved In is at or past the sequence's end, so it marks nothing and all of it is taken; the message says which (`spherecut render` gives it so too) |
| `sequence_marks_unused` | `edit` | An `add_sequence_marker`, or a `set_range` that saves a pair, on a project of one clip at the sequence's start: they are kept, but the window shows none and `render`, `compare` and `look` take none until the project has more clips |
| `sheet_left_out` | `compare` | `sheet` was asked for, but the video's shape leaves its tiles too small to label |

The others are the CLI's, with the meanings `docs/cli-json.md` gives
them: a frame's (`stereo_left_eye`, `stereo_unknown`, `crop_applied`,
`pose_not_applied`, `anisotropy_unavailable`, and damage after the
frame, `truncated`, `damaged` or `io_error`) in `look`, `compare` and a
project's frames; a file's report warnings and damage in `probe`'s
`problems` and `doctor`'s `file`; and an export's in `render`'s answer
(`free_space_unknown`) and a finished `job`'s `report` (`h264_level_6`,
`no_audio`, `audio_encoded` (since M4.9 also for a 360 project's
ambiX copy that turns with the picture, D111), `ambix_not_turned`
(never given since M4.9), `audio_ends_early`, `audio_mixed` and
`stereo_mix` (M5.2, a sequence's mix),
`lens_short`, `not_stabilized`); `not_stabilized` (M4.8) also in `look`,
`compare` and `check` of a project whose media asks for stabilisation
that can't be applied.
A hardware decode or encode that fell back to software isn't a
warning: it is the result's `fallback`.

## Images and output limits

An image inline is a JPEG, 768 px on its long edge by default and at
most 1568 (`size`), of at most 60 KB of base64 (`--image-budget-kb`):
its quality steps down to fit, and past the coarsest it is
`image_too_large`. PNG is there on request (`format: "png"`), within the
same budget. A larger image, up to 4096 px, needs `output` and
`--allow-write`. Each result gives the image's `width`, `height`,
`bytes`, `format` and JPEG `quality`.

60 KB of base64 is 15,000 tokens even for a client that counts it as
text, under Claude Code's 25,000. A model reads an image as about
(width / 28) × (height / 28) tokens, so a 768 × 432 sheet is about 450.
Text results stay under 40,000 characters, below the 50,000 where
Claude Code saves a result to a file instead.

## Limits

Every limit is a constant in `crates/agent/src/limits.rs`, each with a
test; a test checks that each is listed here.

| Limit | Value | What |
|---|---|---|
| `MAX_REQUEST_BYTES` | 1 MiB | the longest message read; a longer line gets -32600 |
| `CALLS_AT_ONCE` | 2 | tool calls that run at once; `ping` and `tools/list` are answered meanwhile |
| `MAX_QUEUED` | 8 | calls that may wait; one more is `busy` |
| `CALL_TIME` | 50 s | a call's time from its request, under Codex's 60 s; then `timed_out` |
| `STUCK_GRACE` | 2 s | past the deadline, a call that hasn't stopped is answered `timed_out` and its worker abandoned |
| `MAX_ABANDONED` | 4 | abandoned workers before the server exits 1 for the client to restart it |
| `EXIT_GRACE` | 1.5 s | how long the server waits for running calls once stdin closes |
| `PROGRESS_EVERY` | 250 ms | the fewest between two progress notifications of a call |
| `FILES_PER_CALL` | 64 | files in one `probe` |
| `FULL_PER_CALL` | 8 | files or clips `probe` gives in full |
| `PAGE_SIZE` | 20 | a folder's clips in a page, by default |
| `MAX_PAGE_SIZE` | 50 | the most a page may hold |
| `FOLDERS_CHARS` | 4,000 | characters of subfolder names a page lists |
| `FOLDER_ENTRIES` | 10,000 | entries a folder's listing keeps |
| `RESULT_CHARS` | 40,000 | the most characters a result's text takes |
| `FIELD_BYTES` | 1 KiB | a string read from a file; longer ones end in `…` |
| `ERROR_CHARS` | 500 | an error's JSON |
| `CHECK_BYTES` | 2 KiB | a `check` result; passed rules' messages, then advice, give way |
| `SPEED_TIME` | 5 s | doctor's `speed` decodes for at most this |
| `MAX_TILES` | 24 | tiles in one `look`: times × views, × 6 for cube, × 12 for seam, × streams for raw (a camera's pair with no calibration, or one the table of cameras refuses to stitch: × its 2 lenses, in every mode but seam, which refuses it) |
| `IMAGE_DEFAULT_EDGE` | 768 px | `look`'s long edge by default |
| `IMAGE_MAX_EDGE` | 1568 px | the longest edge inline |
| `IMAGE_LIMIT_EDGE` | 4096 px | the longest edge at all, to a file |
| `MIN_TILE_WIDTH` | 112 px | the narrowest tile, for its label |
| `INLINE_IMAGE_BYTES` | 60,000 | base64 an inline image may take, by default |
| `MAX_IMAGE_BUDGET` | 5,000,000 | the most `--image-budget-kb` may raise it to |
| `JPEG_QSCALE` | 3 | the JPEG quantizer a look starts at |
| `JPEG_QSCALE_MAX` | 12 | the coarsest it goes to fit |
| `RAW_STREAMS` | 4 | video streams `raw` draws side by side |
| `BUCKETS` | 50 | `analyze`'s buckets by default |
| `MAX_BUCKETS` | 200 | the most buckets |
| `ANALYZE_RESERVE` | 1.5 s | how long before its deadline `analyze` stops to answer |
| `TIMING_PACKETS` | 1,048,576 | packets `timing` holds: 4.8 hours at 60 fps |
| `LISTED` | 20 | times a list in `analyze`'s summary gives |
| `MAX_PIXELS` | 2^27 | the largest picture decoded (D24): over it is `too_large` |
| `EDITS_PER_CALL` | 1,000 | edits in one `edit`, one undo step |
| `PROJECT_EDITS_PER_CALL` | 10,000 | changes to the project one `edit` makes once its operations are planned (a ripple is one for every clip it moves) |
| `LABEL_CHARS` | 200 | characters of an edit's label |
| `VIEW_KEYS` | 200 | keys a track in a `view` part, and markers or a target's keys in theirs |
| `VIEW_CHARS` | 30,000 | characters of keys in a `view` part |
| `HISTORY_STEPS` | 50 | the newest steps the `history` part gives |
| `SUMMARY_MARKERS` | 20 | markers the summary lists |
| `SUMMARY_CLIPS` | 20 | clips the summary lists, track by track; part `sequence` has them all |
| `SEQUENCE_CLIPS` | 100 | clips in a `sequence` part, from `from`, within `VIEW_CHARS` |
| `SEQUENCE_MARKERS` | 20 | the sequence's own markers in a `sequence` part, beside its clips (M5.9) |
| `LOCK_WAIT` | 2 s | how long a call waits for another call's hold of a project; the window's is never waited for |
| `QUEUED_RENDERS` | 4 | jobs, renders or exposure matches, waiting behind the one running; one more is `busy` |
| `FINISHED_JOBS` | 16 | finished jobs `job` reports on |
| `JOB_WAIT` | 45 s | the longest `job` `wait` |
| `JOB_WAIT_MARGIN` | 2 s | a wait ends this long before its call's deadline |
| `CANCEL_WAIT` | 2 s | how long `cancel` waits for a job to stop (a render's file to go) |
| `COMPARE_TIMES` | 24 | times in one `compare` |
| `COMPARE_COUNT` | 8 | times `compare` spreads by default |
| `SHEET_ROWS` | 4 | worst times `compare`'s `sheet` shows |
| `DIFF_GAIN` | 4 | how much the sheet brightens a difference |
| `COMPARE_RESERVE` | 1.5 s | how long before its deadline `compare` stops to answer, plus twice its slowest time |
| `MAX_TOOLS` | 12 | tools through M9 (A1 has 5, A2.2 adds 3, A2.4 2, A2.5 1) |
| `MAX_LIST_BYTES` | 12 KiB | the `tools/list` result, all tools |
| `A1_LIST_BYTES` | 7 KiB | A1's share of it |
| `INSTRUCTIONS_CHARS` | 1,500 | the server's instructions |

`analyze`'s thresholds, in the same module:

| Threshold | Value | What |
|---|---|---|
| `GAP_OVER` | 1.5 | a frame lasting more than this many nominal frames is a gap; round(duration / nominal) − 1 frames are missing |
| `VFR_SPREAD` | 1 % | durations spread past this share of the nominal, plus a tick, are a variable rate |
| `REPEAT_UNDER` | 5 % | a non-key packet under this share of the median non-key packet is a repeated picture |
| `MOTION_GRID` | 64 × 32 | the grid `motion` averages each frame's luma to |
| `CUT_OVER_MEDIAN` | 6 | a change this many times the median of the frames around it, and over `CUT_FLOOR`, is a cut |
| `CUT_FLOOR` | 12 | the least change (0 to 255) that is a cut |
| `CUT_WINDOW` | 15 | frames the median is taken over |
| `CLIP_LEVEL` | 0.999 | a sample at or past this, in a run of `CLIP_RUN`, is clipped |
| `CLIP_RUN` | 3 | samples in a row that are clipping |
| `SILENCE_DBFS` | −60 dBFS | quieter than this on every channel, as 10 ms RMS, is silent |
| `SILENCE_MIN` | 500 ms | the shortest silence |
| `DBFS_FLOOR` | −120 dBFS | the floor of every dBFS given |

## Schema version

The tools' arguments and results are schema version 1, which
`spherecut call` names `spherecut.call/1`. Within a version, fields are
only added, never renamed or given a new meaning, and a code keeps its
name and meaning (D27). A change that breaks that is a new version, with
the one exception the table's row of 2027-01-01 names.

| Version | Date | Change |
|---|---|---|
| 1 | 2026-10-30 | A1: `probe`, `look`, `analyze`, `check`, `doctor` |
| 1 | 2026-10-31 | A2, fields and tools added: `project`, `edit`, `undo`, `render`, `job`, `compare`; `project` in `look` and `check` |
| 1 | 2026-11-01 | M3.2, fields added to a camera file's summary in `probe`: `camera_detail`, `video_streams`, `lenses`, `calibration`, `geometry`, `companion`, `exposure_entries`, `records` |
| 1 | 2026-11-13 | M3.9, ops and codes added: `set_source`, `set_stitch`, `set_caps`; `source` in `project`'s media; the errors `calibration_mismatch` and `not_yet`; the warning `no_calibration` |
| 1 | 2026-11-14 | M3.7: `look` stitches an Insta360 camera's pair; the warning `not_stitchable` |
| 1 | 2026-12-01 | M3.11: `render`, `compare`, `check` and `look` with `project` take a camera's pair; the error `lenses_apart` |
| 1 | 2026-12-01 | M4.7, fields and ops added: `set_stabilize` (schema 4, D110), `stabilize` in `project`'s media, the warning `no_imu` |
| 1 | 2026-12-01 | M4.8: a project's renders (`look`, `compare`, `check`, `render`) turned by its media's `stabilize` block (D109); the warning `not_stabilized` |
| 1 | 2026-12-01 | M4.9, fields and values added: `analyze` `kind: "telemetry"` and the error `no_imu` (D112); `imu` in `probe`'s camera summary; a 360 render's ambiX turned with the picture, so its copy is encoded again (`audio_encoded`) and `ambix_not_turned` is no longer given (D111) |
| 1 | 2026-12-02 | M3.13 and M3.16: `look` `mode: "seam"`; `edit`'s `apply_profile`, the error `bad_profile`, the warning `other_calibration` |
| 1 | 2026-12-03 | M3.15: `set_stitch` with `gains` `{"mode": "auto"}` alone starts an exposure match, a `job` of `kind` `"exposure_match"`; the error `stale_basis` |
| 1 | 2026-12-21 | M3.20: a media's caps drawn in every project render; `set_caps` reads the PNG beneath the roots; the error `bad_patch` |
| 1 | 2027-01-01 | M3.21, the one field taken away: `serial` in `probe`'s `camera_detail`, since a summary leaves a camera's serial out (a `full` report names it, as it did) |
| 1 | 2027-01-02 | M5.8, an op added: `edit`'s `set_media_path` (D129), the warning `other_copy` |
