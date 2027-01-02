# Spherecut M5 (Timeline): the implementation plan

*Written 2027-01-01 in the thread "Build M5 timeline editing", after Pat's "start on m5"
(2027-01-01 18:01Z), at main 60abc69. PLAN.md's M5 section and PROMPT.md's Timeline
paragraph are the brief; this file is how they get built. Decisions take D120 upward
(M3 keeps D80 to D99, next D87; M4 keeps D100 to D119, next D113). Facts carry the tags
of the earlier plans: [code] read in this repository at 60abc69, [design] chosen here,
[guess] not yet checked.*

*Pat's message of 2027-01-01 supersedes the 2026-12-10 agreement that no feature slice
starts before 0.1. 0.1 itself (Pat's first real edit and private upload) is still open
and M5 doesn't wait on it; M5 is built so that the 0.1 edit Pat makes can use it.*

## 0. Amendments (read first)

Later changes to this plan are listed here, newest last, each with the date, the slice
and what it replaces, as m3-plan.md's section 0 does.

### Amendment 1 (2027-01-01, M5.1's build)

- **3.1, the frame grid.** Edges are exact times and validation doesn't hold them to
  the sequence's grid: frame n shows what is under n/rate, the window and agents cut on
  the grid, and a change of rate never invalidates a project (D120 as recorded).
- **3.2, schema 5.** Schema 5 holds M5.1's keys (audio tracks; a track's `name`,
  `muted`, `locked`; a clip's `link`), each written only when set. Later slices' keys
  (speed, transitions, nesting, sequence markers) come with their slices, optional with
  a default, so a file M5.1 writes still opens; a slice whose key can't default bumps
  the schema.
- **3.3, limits.** `SEQUENCES` stays 1 until M5.12 adds the edits that make more; a
  sequence needs a video track and a clip. An audio-only media (a music bed) isn't a
  media yet: `Media` needs a picture, and M5.9 or M6 relaxes it.
- **3.4, the primitives.** Besides `SetClip` and `SetLink`, tracks have `AddTrack`
  (empty), `RemoveTrack` (empty) and `SetTrack` (name, mute, lock). `AddClip` with a
  `link` links its partner back and `RemoveClip` unlinks it, so each undoes the other.
  Ripple delete is refused when a clip on another unlocked track sits in the gap (lock
  that track or lift); a slide stops at the sequence's end. Operations plan on a copy,
  edit by edit (D121), and per-edit validation stays.
- **Until a surface reads a sequence.** `Project::single_clip(surface)` refuses a
  sequence of more than one clip, or one clip not at 0, by the surface's name: the
  export, `render` and `frame --project`, agents' project tools and the window call it,
  until M5.2 to M5.5 make each read the sequence.

### Amendment 2 (2027-01-01, M5.2's build)

- **4, the plan.** `SequencePlan` holds segments (runs of frames of one shot) of
  `Shot::Gap` or `Shot::Clip { clip, media, at, start }`; `Transition` comes with
  M5.10. `FramePlan` stays for one clip's still paths; a one-clip project at 0 plans
  the same frames either way (a test). A clip of a camera's pair ends where the pair
  ends, what lies under it showing after; one whose pair ends at or before the first
  frame it shows is refused, naming the clip. The mix doesn't clamp a pair clip's
  sound.
- **4, decoders.** No pool and no decoder opened a cut ahead on a thread of its own:
  the first media's setup decoders serve its first segment, a cut to the same media
  within 2 s after its decoder's place decodes through (the plan's guess, not yet
  measured on odin), and any other cut opens the media's decoders and seeks exactly on
  the decode thread. So a cut can stall the decode stage for an open and a seek, which
  the queues between stages partly absorb (the cost is in PROGRESS's M5.2 note); a
  decoder opened ahead is the next step if odin's cuts show a stall in the encode.
- **4, render.** The renderer is one for the sequence: at a change of media it takes
  that media's caps and clears its memory of late pairs, and is never rebuilt. A gap
  is black (`YuvImage::black`), not rendered.
- **4, audio.** The clips heard are those on unmuted tracks, video and audio, but a
  video clip linked to an audio clip; a video clip under another still sounds. Copy is
  kept only for one clip at 0; any other sequence with `copy` mixes with the warning
  `audio_mixed`, and a 360 mix of ambiX and other clips is stereo with `stereo_mix`.
  Each clip's first and last sample are rounded once from its exact time in the
  export. Speed and crossfades come with M5.11 and M5.10.
- **4, surfaces.** No `--sequence` flag while a project holds one sequence (M5.12).
  `render`'s `--range` is sequence time through `ExportJob::range`, not a changed
  trim. `media_offline` names the clip but doesn't point at relinking, which is M5.8's.
  `frame --project` of a gap writes a black PNG with `frame`, `view`, `decode`,
  `color` and `source` null and `filter` and `renderer` `none` (a contract change,
  documented); a frame of a pair clip past the pair's end is `out_of_range` there,
  where the export shows what lies under it.
- **8, agents.** `render`, `look`, `compare` and `check` read a sequence in M5.2 rather
  than M5.3, since they share `sequence::load`; no parameter was added: `range` and
  `from` are the clip's media time for one clip at 0, as before, and the sequence's
  time otherwise, and render.json and compare.json say so in fewer bytes (tools/list
  12,282 of 12,288). `look`'s `seam` mode stays one clip.
- **After the review.** The media an export sets up, and refuses for their picture, are
  those its frames show (`plan::shown_media`, and past a pair's early end whatever that
  reveals, set up as it is reached), never a file heard only; `check`'s 10-bit
  prediction reads the same. `look` and `compare` refuse a pair clip with no frame of
  its own as the export does (`SequencePlan::pair_too_short`). A clip on a muted track
  is never M2's one clip: `single_clip` refuses it, and it renders as a sequence,
  black and silent.

### Amendment 3 (2027-01-01, M5.3's build)

- **8, the operations' forms.** `insert` and `overwrite` take `track`, `at`, `media`,
  `source` `{start, end}`, an optional `audio` track and an optional `view` in
  `add_clip`'s form; without one the clip gets the view a new project starts with, its
  keys at the source's start (`InitialView::anim`, which `Project::untitled` now uses
  too). `razor` takes `at` and `tracks` (every track by default; a locked one is left
  alone); `lift` and `ripple_delete` `clips`; `trim` `clip`, `edge`, `by` and
  `ripple`; `roll`, `slip` and `slide` `clip` and `by`; `move_clips` `clips`, `by` and
  `to`; each but `razor` a `linked`, true by default. `at` is the sequence's time and
  frames, `source` the media's, and `by` a signed time at the sequence's rate (a sign
  before any of A1's forms, or `[num, den]` with a signed `num`), the only signed time
  an agent gives. They are the server's ops (`reference::SERVER_OPS`) after
  `apply_profile`.
- **8, an operation that changes nothing is refused**, `bad_edit` at `edits[i]`:
  `out_of_range` where the whole `by` was clamped (naming what stopped it), `invalid`
  for a razor over a gap or on a cut, a `by` of 0, or a lift of no clip. The agent
  asked for a change that can't be made, usually from a wrong picture of the timeline;
  a refusal says so where a warning is easily missed, and a no-op would record a step
  that does nothing (or, were every edit of a call empty, no step, a result shape of
  its own).
- **8, the answer.** `ids` keeps its shape, one entry a wire edit that added
  something; an insert's or overwrite's new clip comes first, then its sound, then the
  second halves of the clips it cut (core adds those first). `clamped` lists
  `{edit, by}`, `by` what was left out with the ask's sign, only where there is a clamp.
  `ids` stops at 28,000 characters and `clamped` at 4,000, each counting the rest (`ids_left_out`,
  `clamped_left_out`): `RESULT_CHARS` is checked after the save, and a call of many
  razors could pass it. `outside_trim` leaves out the clips an operation added, moved,
  trimmed or cut, whose keys and markers stay in the file's time by design (D120,
  D121). An operation read after an earlier edit of the call was refused isn't
  planned: the scratch copy isn't what it would be planned on.
- **8, `project`.** Part `sequence` already was a value of `part`; it now takes `from`
  and `to` (the sequence's time) and lists the clips that start between them, in time
  order across the tracks, a page of at most `SEQUENCE_CLIPS` (100) or `VIEW_CHARS` of
  clips, with `more` and `next_from` as the view part pages keys (a time starts at
  most one clip a track, so a page always lists some). The summary listed every clip,
  which a sequence of 10,000 makes a few MB against its few KB: it lists
  `SUMMARY_CLIPS` (20), track by track, each with its `track`, and `clips_left_out`.
  No new part value: project.json's words say part sequence's times are the
  sequence's, the bytes taken from `part`'s description, tools/list 12,286 of 12,288;
  no raise and no D130.
- **8, the other ops** m5-plan 8 lists: `link`, `add_track` and `set_track` are
  M5.1's `set_link`, `add_track` and `set_track`; the transition, speed, nesting,
  relinking and sequence ops come with M5.8 to M5.12.
- **10, the end to end test** (an agent's cut rendered as the library exports the same
  operations' project) takes 6 s here and is a `Why::Cost` line in the heavy set,
  since M5.2 left Tier 1's total at its limit.

### Amendment 4 (2027-01-01, M5.4's build)

- **4 and 5, one plan.** `SequencePlan`, `Segment`, `Shot`, `frame_count`,
  `shown_media`, `TooShort` and `PlanError` moved from the export to
  `core::project::plan`, with the clips heard (`heard`, amendment 2's rule, which the
  export's mix and playback's both read) and `frame_at` (the frame under a time). The
  export names them as before (`pub use`), its errors' words unchanged; playback
  doesn't depend on the export. So preview and export share one rule.
- **5.1, runs, and slips on the other player.** The plan had the same player seek at a
  razor cut and at a slip. Built: the plan is cut into runs, the stretches that show one
  media at one offset (`start − at`) with no frame between them, so a razor's cut is
  inside a run and the player showing it plays straight on, no seek (measured: the
  gate's four razor cuts add none; its 16 runs are 16 opens or seeks, none superseded,
  no frame skipped or dropped). Every other cut, a slip of the same file too, switches
  players: a seek in the player on screen pauses the clock and holds the frame until
  the seek lands, uploads and prerolls, a hold at every slip, where the other player
  waits at the slip's first frame already. The cost is a second decoder on the file,
  which every cut between files pays anyway.
- **5.1, an open at the cut's frame.** The waiting player opens the next run's file at
  its first frame (`Player::open_at`, crate-only), not at frame 0 and then seeks.
- **5.1, the time worked out once.** The sequence player works out each present's time
  as a player does (the latency, never back while playing, the A/V offset) from the
  sequence's clock and gives it, held to the sequence's frame there, to the player on
  screen (`present_for`): the clip it reports is the one whose frame shows, and a clip
  faster than the sequence shows the frames the export would (a 60 fps clip in a 30 fps
  sequence shows every other frame). Each player's clock is a view of the sequence's,
  `t + start − at`, while on screen, and a clock of its own, never running, while it
  waits.
- **5.1, a late cut holds.** When the waiting player hasn't landed by its cut, the
  sequence holds its clock at the cut's first frame, the last frame shown staying up,
  and plays on once it lands, as a seek does.
- **5.2, the sound.** `SequenceAudio`'s thread, `audio-mix`, opens the output only once a
  sequence has sound, and only on a device: with no sound or no device the sequence
  stays on the clock a silent file plays on, where a file's player takes the null
  output. It mixes each epoch in blocks, a clip's reader opened as the blocks reach it
  and seeked exactly, each media's time 0 read once from its video stream's first
  frame. The players open with no audio, so their prerolls don't wait for sound: the
  audio clock's own wait for its epoch's sound holds the video instead.
- **5.1, GPU slots and memory.** Two players are two slot rings, `SURFACE_CAP` as it
  was: 2 × 4 slots for plain files, 2 × 6 for locked pairs. A slot (mips included) is
  56 MiB for 8K NV12 and 112 MiB for 8K P010, 28 and 56 MiB for an X5 lens of 3840 ×
  3840: 900 MiB for two 8K P010 players, 675 MiB for two locked 10-bit pairs. Risk 1's
  measure on odin and huginn is a row owed. Each player has its own frame cache, at the
  budget's size each, so a sequence's caches hold twice a file's; odin's row should
  measure that too.
- **Left for M5.5 and after.** The window doesn't play a sequence yet (its
  `single_clip` guard stays); an LRV proxy's offset and a pair's early end (the plan's
  `ended`) aren't taken in the sequence player; a play span or a loop over part of a
  sequence (the file's `PlaySpan`) has no sequence form yet; JKL is M5.7.
- **After the review (2027-01-02).**
  - *5.1, the sequence owns its time.* A cut is crossed only playing on into a later
    run. A keyframe seek whose landing is outside its clip's run (its keyframe before
    the run's first frame) is sought again exactly, at the frame asked for held to the
    run; seeks while playing are exact, and a play during a keyframe seek seeks
    exactly. A frame that starts before its run (a file slower than the sequence, or
    a keyframe) is the run's clip's, not the clip before's. A player a seek took off
    its run no longer waits for it.
  - *5.1, a file shorter than its clip.* The time the player on screen is given is
    held below its file's end, so it never reaches its own end and pauses the
    sequence: its last frame stays up over the rest of the clip while the clock runs
    on (`SequenceEvent::ClipShort`, once a run).
  - *5.1, a file that can't open plays as offline.* Its clips show as
    `SequenceShown::Offline` (black) on the sequence's clock, as a gap, and playback
    goes on (`SequenceEvent::Offline`, once); `set_opens` tries again. Chosen over
    pausing there: the rest of the sequence stays watchable with a file missing, and
    the window can say which.
  - *5.1, edits.* An edit that leaves the run under the playhead as it was (the same
    media at the same offset from the same time, at the same rate) plays on with no
    seek, and a waiting player whose run is kept keeps waiting; any other edit is a
    seek to the playhead. Any error of `set_sequence` drops the sequence before it.
  - *5.2, an edit's sound.* When what the plan sounds over the two seconds from the
    playhead (past the ring's half second) changed, `set_sequence` starts a new epoch
    of the output's clock where it stands, paused too (`AudioClock::restart`), so no
    sound queued before the edit plays after it; an edit further off leaves the sound
    alone.
  - *For M5.5.* `SequenceEvent::Player` carries the media whose file the player had
    open, `SequenceShown::Clip` the player it came from; `present` can return `None`
    mid-sequence (a file just opened, nothing shown before it).
- **Tier 1.** The new tests take about 1.2 s of libtest's time (1.7 s under load), in
  one binary; none is a heavy-set line.

### Amendment 5 (2027-01-02, M5.5's build)

- **6.1, one clip stays on one player.** The window plays a project of more than one
  clip through `SequencePlayer`; a project of one clip (M2's untitled project, a
  camera's file) stays on the window's one `Player`, with everything M2 to M4 built on
  it: the camera panes, the LRV proxy, the play span and loop, the lock's notices and
  their never-blocks tests. An edit that makes one clip two, or two one, switches at
  the playhead; undo switches back. The sequence player's snapshot stands in for the
  player's in the transport and the keys.
- **6.1, the clip in focus and the clip on screen.** The strip, the Inspector and the
  camera panes act on one clip: the one selected in the timeline, else the one under
  the playhead (`Doc::focus`). The strip shows that clip's keys at its source time
  under the playhead. The picture is the clip on screen's, whatever is selected: its
  view, its media's caps, and a turn of the view or Alt+K key that clip
  (`AppState::on_picture`); in a gap a turn of the view is a look-around and Alt+K
  says there is nothing to key. The focus moves at a cut without ending anything, and
  waits while a pane has a number, a curve, a drag or a seam drag under way (review
  of M5.5, findings 1 and 14).
- **6.1, under the viewer, not a bottom row.** The default layout puts the pane under
  the viewer in the viewer's column (2 : 1), so the side panes keep their height; a
  saved layout gets it there too where its viewer is in a row or tabs (the column's
  tab titled as the viewer), after the viewer at half its share where the viewer is
  already in a column (so that its share against the others stands while the pane is
  hidden), and as a side pane where the viewer is in a grid. The wheel over the
  tracks' names scrolls the tracks under the ruler. The pane is hidden in the reframer's
  layout (a project of one clip) unless View ▸ Timeline asks for it: 6.1's "adding a
  second clip shows the timeline pane", and every test of the reframer keeps its
  layout.
- **6.1, R and Delete.** R is the ripple tool only while the pane shows; R alone no
  longer resets the view anywhere (Shift+R does, 6.3). Delete lifts the clips selected;
  with none selected it does what it did (the strip's keys). The selection made last
  wins: a key or a marker clicked in the strip unselects the timeline's clips, a clip
  selected unselects the strip's keys. V, B, N, Y, U and S are the pane's only while
  it shows.
- **6.1, the strip in a sequence.** Its In and Out handles are core's trim of the
  focused clip's head or tail, not rippling, with its linked partner ("Move in",
  "Move out"), so the clip's frames stay where they are; Edit ▸ Set in and Set out
  set the sequence's marks as I and O do; a click in the strip past the clip's trim
  seeks to the trim's edge, not into a neighbour.
- **6.1, gestures.** A gesture is planned on the project as it was at the press, each
  move, and recorded on release as one step labelled by its operation ("Move clips",
  "Trim", "Ripple trim", "Roll", "Slip", "Slide"); a project changed during the drag
  (an agent, say) drops it and says so. A change of the view still settling when a
  drag begins is kept first, as its own step. Escape ends the drag as egui does, and that press starts
  no other until let go. A slip moves the source by the pointer's motion (right
  shows later source). A press at a cut takes the edge of the clip the pointer is on.
- **6.1, snapping.** To the other clips' heads and tails, the playhead (on the frame it
  shows) and In and Out; not yet to markers, which M5.9 draws. The moved clips' own
  edges and a rolled cut's two clips are no targets, nor, for the razor, the clicked
  track's own cuts and ends, where core cuts nothing; a razor that cuts nothing says
  so. A ripple trim of a head snaps the tail, the edge core moves.
- **6.1, In and Out.** I and O in a sequence set the window's In and Out on the
  sequence's frame grid (Out after the frame under the playhead), drawn on the ruler
  and snapped to; not saved, since the model holds no range before M5.9's markers. A
  play span or loop over part of a sequence isn't built: Ctrl+L stays the one clip's.
- **6.1, thumbnails and waveforms.** A job a file (`crate::peeks`), at most two at
  once, makes up to 32 pictures of 64 × 32 spread over the file (one a frame when
  fewer; decoded exactly when they are under 2 s apart, else at keyframes) and the
  first audio stream's peaks, 50 a second, mixed to one channel at 8 kHz. A picture
  is the frame's nearest samples turned to RGB by its matrix and range, without its
  transfer; a pair of lenses shows as stored. The cache is one file a media under
  `spherecut/timeline` in the config home, keyed by path, fingerprint and stream, none
  under `--smoke`; a file that can't be read or written costs only time. A clip shows
  the nearest pictures to its ends. The peaks start at the video's first frame, as the
  sound plays; a file without audio has none, while audio that can't be read, or the
  window's close, fails the job and caches nothing. Pending jobs keep the window
  repainting, and their answers are taken each pass whether or not the pane draws.
- **6.1, what a sequence can't show.** A clip whose file changed says so on open, as
  the one clip's does, in one notice for all; a clip of an EAC pair, or of a camera's
  pair whose rig was refused, is black with its file named and why, and a notice.
- **Left.** Stabilisation isn't drawn in a sequence, nor an EAC pair; a cap patch is
  loaded for the clip on screen's media once it is on screen, so a cut to another
  media's clip can show a few frames without its patch; markers and
  transitions aren't drawn (M5.9, M5.10); the `gui_timeline` Tier 2 row (500 clips)
  isn't written.
- **Tier 1.** After the review, about 1.7 s of libtest's time added
  (`never_blocks_timeline` and `peeks`', `timeline_pane`'s and the layouts' unit
  tests); the timeline binary, each test a window playing a sequence, is a whole
  `Why::Cost` line of the heavy set.

### Amendment 6 (2027-01-02, M5.6's build)

- **6.2, a list, the last of the lower row's tabs.** The bin is a list (no grid): a
  thumbnail, the name, duration, size, rate and file size, the camera and model, the
  LRV and offline state in each row, with the whole line as its hover text. It is
  `Pane::LATER`, after the lower row's tabs (Curves, Sphere, Stitch, Stabilize), not one of
  the side panes, so that every pane M5.5 placed keeps its place in the default layout,
  in saved layouts (which gain it there through `with_every_pane`) and in the tests
  that look panes up by their order.
- **6.2, what an add is.** An add probes the file and opens its first video stream on
  a job, as opening a lone file does (`source::make`), and applies one `add_media`
  step, "Add media". It refuses, in a notice, a file the window would make no project
  of (a camera's pair it doesn't stitch, a picture whose metadata names another
  projection), a project file, a file already in the bin, and an Insta360 LRV by its
  name, which plays in its master's place (D80), the words naming the master (the
  Files pane's Add is off on its row). An add doesn't apply the
  camera's default stitch profile or start an exposure analysis, as a new camera
  project does: the bin holds media, and Stitch's panes do that to the one in focus.
  Files dropped with no project open open the first that can make a project by its
  name (not an LRV or a project file), as File ▸ Open does, and go into the bin of the
  project it makes; when it makes none, the rest are named in a notice. Files dropped
  with a project are named in a notice: the project opens. Refusals that come together
  are listed in one notice, the last four, and one after a dismissed one shows
  (`Notices::refuse`). File names and camera strings are shown with their control and
  direction marks escaped. What a row says beyond the media entry (offline,
  camera, proxy, sound, and the probe's words the Info pane shows for the selection)
  comes from a job a file, two at once, kept by path and fingerprint; "Check files"
  asks again. Removing a media that clips use is refused by a notice naming each clip
  with its track and time, as core's `in_use` refuses it. The Info pane shows the bin's
  selection above the open file's lines, with Unselect (and Escape over the bin) to
  clear it.
- **6.2, the source view has a player of its own.** The source plays on a second
  `Player` (the one-file path, with its own clock), not on the window's one player, so
  that the project keeps its file, its camera panes, its LRV proxy and its lock, or
  the sequence player its sequence, paused where it was, and the switch back shows the
  project at its playhead at once. The player is made at each open and let go at each
  close (told to stop, which never waits, and joined on a job), so an idle source holds
  no slots or frames; a source closes with its project, and the next project shows its
  own view. While the source plays the window asks for a pass every frame, and the
  export and the stitch jobs stand aside, as for the project's playback. It opens the media's original file (not its LRV),
  a camera's pair locked and stitched through the rig its source builds, through the
  view a new clip gets; a drag there is a look-around, nothing is keyed, and the
  Edit menu's Key the view and Add marker are off. The playhead and In and Out are
  kept by file for the window's life, not saved. A row at the viewer's top, "Viewer:
  Timeline | Source: name", shows which the viewer shows and switches; it appears once
  a source has been opened.
- **6.2, `,` and `.` only in the source view.** They insert and overwrite while the
  source view shows; elsewhere they still step a frame back and forward, as they did
  since M2 (the reframer's keys, which its tests use). After each the playhead goes to
  the new clip's end, as an editor's does, so a second `,` follows the first.
- **6.2, cuts on the sequence's grid** (amendment 1's rule). A cut's length is made
  the nearest whole number of the sequence's frames, at least one, one fewer where that
  would pass the file's end (`timeline::on_sequence_grid`), for `,`, `.`, a drop and
  agents' `insert` and `overwrite` alike: a file at another rate than the sequence's
  then ends on a frame, and an insert moves what follows by whole frames.
- **6.2, targets.** One video track and one audio track are targeted, the first of
  each kind until a T switch in the track's header picks another or turns it off. They
  are the window's, not saved, and reset when another project opens. The linked sound
  goes onto the targeted audio track when the media has sound, as the bin's facts job
  says (a source opened asks for them, drawn or not), or the source player when it plays
  the file's sound; the player's "no" isn't taken, since it says so too when no output
  opened. Before either knows, the cut is refused with words rather than guessed.
- **6.2, a drop.** A bin row or the source bar's "Drag to timeline" handle dropped on
  the tracks overwrites at the drop point, as a dragged clip lands over what is there;
  Ctrl makes it an insert. A drop on a video track's row uses that track, else the
  targeted one. The cut's head and tail snap as a moved clip's do; the project core's
  plan makes is drawn while held; a project changed since the cut came over the tracks
  drops it at the release and says so, as M5.5's gestures do.
- **6.4, Open Recent.** The list takes each file the window opens, as the open
  starts (the Files pane, the command line, the menu, a project dropped on the window),
  and each project once saved; at most 10, newest first, each once (also when a stored
  copy is edited by hand). Whether each is there is read on a job while the menu shows,
  never on the UI thread, and read again after 2 s. One that isn't there is dimmed
  with "(not there)" after its name; a click opens nothing and the Project notice says
  why; it stays until "Forget missing files" is chosen. Restore defaults keeps the list.
  A path that isn't UTF-8 isn't kept, since the settings' JSON would refuse it and store
  nothing.
- **Left.** The bin has no grid, no sort and no folders; a source's playhead and marks
  aren't saved; the source view plays no LRV proxy; an add applies no default stitch
  profile or exposure analysis. At the default 960-point window the source bar's Clear
  button and the lower row's last tabs (the bin among them) can sit past the strip's
  edge, behind its scroll arrow.
- **Tier 1.** After the review, about 1.8 s of libtest's time added: `never_blocks_bin`
  (1.7 s) and the unit tests of `insert`, `source_view`, `recent`, `notices`, the
  layouts, the settings, core's grid and agents' cut. The window tests (`tests/bin.rs`,
  four tests, about 12 s) are a whole `Why::Cost` line of the heavy set.

### Amendment 7 (2027-01-02, M5.7's build)

- **6.3, scopes and conflicts.** Each `Action` has a scope: the whole window, the
  project's view (not the source view), the source view, the timeline while it shows,
  or the bin under the pointer. The source view is a mode: a chord bound there wins
  over the same chord bound for the whole window while it shows (so `,` and `.` insert
  and overwrite there and step a frame elsewhere, amendment 6's rule). Any other two
  bindings of one chord conflict whatever their scopes, the timeline's against the
  window's too, since the timeline shows through most of an edit; the map never holds
  a conflict, and a remap that would make one is refused in words naming the holder.
  A chord matches its Ctrl, Shift and Alt exactly (Shift+R and R are two chords), but
  a key that needs Shift on some layouts (`+`, a bracket) matches with Shift held when
  that shifted chord is bound to nothing. Only actions that say so repeat while held
  (steps, zooms, undo), never a shuttle key or a toggle.
- **6.3, what is stored and what is listed.** `Settings` keeps the actions whose chords
  differ from their defaults, by name; a stored name or chord this version doesn't
  know, or one that would conflict, is left out rather than losing every setting. The
  settings window's Restore defaults keeps the shortcuts (as it keeps the last folder
  and the recent files); the Shortcuts page has its own "Restore default shortcuts".
  An action with no default chord is listed in `MENU_ONLY` with where it is reached: a
  menu item, which a chord added on the Shortcuts page runs too, or a pane's button or
  a drag, which no key runs.
- **6.3, the defaults.** Today's keys stay where they don't clash, with the editor's
  set added: J, K and L; Shift+J and Shift+L at ½; Up and Down to the cut before and
  after (a clip's edge on any track in a sequence, the clip's In and Out for one clip,
  the source's In or start and Out or end in the source view); Ctrl+K cuts every
  unlocked track at the playhead (core's razor with its tracks left out); M adds a
  marker; V B R N Y U and S are M5.5's tools and snapping; Shift+R resets the view. K,
  which played and paused since M2, now stops (Space still plays and pauses).
- **5.4, rates.** `core::clock::RATES` is 1, 2, 4 and 8 and ½ and ¼, each either way:
  −½ and −¼ are added so that Shift+J and K held with J play backwards slowly as
  Shift+L and K with L play forwards. A clock of one rate (the audio clock) takes only
  1. A file with sound plays on a `RatedClock`, the audio clock at 1 and the player's
  own clock at any other rate with the sound paused: the sound is muted at every rate
  but 1, ½ and ¼ too (5.4 mutes them), and at 1 again it starts from the time
  reached, as after a seek. Pitch-kept 2x waits for M5.11's stretch. A speed change
  keeps the presenter's look-ahead, so the picture never steps back a frame when the
  clock slows down.
- **5.4, fast and reverse play.** Fast, the decoder catches up as at 1 when it falls
  behind (counted as dropped), and the frames a present passes over for the rate alone
  count as skipped. Backwards, the cache's window lies before the frame that holds the
  playhead; the workers decode each stretch before the frames held, from its keyframe
  (or, far behind, the stretch holding the clock's time, decode-dropping the frames
  between); the upload thread follows the run links back; the presenter shows the frame
  holding the clock's time, or while that isn't made yet the nearest after it (never
  an earlier one, which the clock hasn't come back to), and the snapshot's `behind`
  says when it is more than a frame after the clock, which the transport shows as
  "behind" (risk 5). A reverse play stops on the first frame, as a forward one stops on
  the last. A sequence crosses its cuts backwards, the other player prepared at the run
  before's last frame, and stops at the sequence's start.
- **5.4, JKL.** L plays forward at 1 and doubles at each press while it plays forward
  at 1 or more, up to 8 (from ½ or ¼ it goes to 1); J mirrors it; K pauses and puts the
  rate back to 1; Space plays at 1. With K held a press of L or J steps a frame, and the
  two held on together for 0.25 s of the window's time (`shuttle::HOLD`) play at ¼ that
  way until either is let go. The keys drive the player the viewer shows: the source's
  in the source view, else the sequence's, else the one clip's. The transport and the
  source bar show the rate when it isn't 1.
- **5.4, audio scrub.** A grain is asked at each keyframe seek (a drag of the scrub bar,
  the strip, the ruler or the source bar) and each step, never while playing, and not
  while the position runs back faster than four times real time (`scrub::BACK_LIMIT`).
  The decode side (a file's `audio-decode`, or the sequence's `audio-mix` with readers
  of the grain's own) decodes 40 ms there and hands it over with 5 ms fades through two
  slots of atomics made with the output; the real-time callback, while the clock is
  paused, plays the newest grain once after the one playing, with no lock and no
  allocation. A paused device stream plays again while a grain is waiting. The exact
  seek that follows a rest of the pointer asks no second grain.
- **5.4, the loops.** The sequence player takes a loop span (`set_loop`), the window's
  In to Out, or the sequence's start or end where a mark isn't set, while Ctrl+L
  loops: a play that crosses the end seeks to the start and plays on, and backwards
  from the start to the last frame, as the one clip's looping span does (so a loop is a
  seek, with its hold at the loop point). A play from outside the span plays on as
  without one. The source view has its own loop flag, toggled by Ctrl+L while it shows,
  over its own In and Out on its player's span; the project's is left as it was. Both
  players keep the time a stopped play will start from, so a play from the loop's last
  frame goes round even when its first present comes late. This does what D125's
  "revisit if" named: the loop moved to the sequence player.
- **After the review (2027-01-02).**
  - *5.4, the reverse window is full by the cache's own rule.* `back_reach` says full
    when the frame before the earliest held would not be let in (its time past the
    window's reach, or its bytes or surfaces over the caps), not only when the reach
    falls on a frame's time; a worker whose pass stored nothing waits for the cache to
    change instead of decoding the same stretch again.
  - *5.4, open GOPs backwards.* A keyframe seek to a frame among a keyframe's leading
    pictures lands on that keyframe, after them; the worker seeks again further back,
    a frame and then twice as far each time, until it lands before the frames held or
    at the stream's start, so no frame before a keyframe is skipped.
  - *5.4, a span's start backwards.* A reverse play stops (or, looping, goes round to
    the span's last frame) where it crosses the span's start; one started before the
    start plays on to the stream's start, as a forward play from past the end plays on.
    A step clears the time the crossing is judged from.
  - *5.4, the A/V offset only at 1.* The offset lines the picture up with the sound,
    and the sound plays only at 1, so off 1 the picture is shown at the clock's time,
    in one clip and in a sequence.
  - *5.4, grains and play.* A play drops any grain asked or handed over, so a grain
    asked just before a play off 1 never sounds; the callback drops one playing that
    was dropped.
  - *5.4, JKL.* While K and L (or J) are held on together before ¼ begins, the window
    asks for a pass when the hold ends, since a paused player asks for none. Space
    reads what the player says now, so J then Space in one pass pauses at −1. The stop
    and shuttle keys are held whatever modifiers come with them.
  - *6.3.* Up and Down are left to a widget with the keyboard focus (a drag value, a
    slider, a button reached by Tab), whatever they are bound to. The look-around
    badge, the Inspector's "keys it" hints and the overlay's checkbox say the chords
    the map has, as the menus do.
- **Left.** Pitch-kept fast sound (M5.11); reverse and 8x on 8K long-GOP HEVC measured
  on odin (risk 5); the window's grains are checked for one clip on a null device, the
  sequence's grains in the playback crate only; each `set_sequence` that changes the
  run under the playhead still seeks (M5.4 and M5.5's item). Left and Right are still
  taken from a focused widget, as before M5.7; a reverse pass under way decodes to the
  end of the stretch it set out to fill even once the playhead has passed back over it.
- **Tier 1.** After the review, about 4.6 s of libtest's time added:
  `never_blocks_keys` (2.9 s), the new playback tests (about 1.7 s of their binaries'
  time: engine 1.3 s, sequence 0.25 s, av_sync 0.2 s, cache and lock nothing
  measurable; 6.2 s one by one) and the unit tests of `keymap`, `shuttle`, `reframe`,
  the clocks and the grains (within the noise of their binaries). The window tests
  (`tests/keys.rs`, two tests, about 6 s) are a whole `Why::Cost` line of the heavy
  set.

### Amendment 8 (2027-01-02, M5.8's build)

- **3.2 and 7, no new schema (D129).** `Edit::SetMediaPath { media, path, fingerprint }`
  is the 31st op and changes only what a media already holds, so a relinked project is
  a schema 5 file as before, and every build that reads schema 5 opens it: the project
  schema stays 5 and the history's 1. An older build that meets a `set_media_path` step
  in a history can't read that history and opens the project with a fresh one and its
  notice (the a2-plan 3.3 path; a test does this with an op no build knows), losing
  undo steps only; a bump of the project schema would have made it refuse a project it
  reads correctly, and one of the history's would have dropped every history, not only
  those holding a relink. M4's schema 4 was for media's new `stabilize` key, not for
  `set_stabilize`, and the history stayed 1 through 30 ops. Because no older build can
  read the op, a `set_media_path` step's paths are written relative to the project's
  folder in the history, as a cap patch's are, so a folder moved whole undoes and
  redoes to files where they are.
- **7, the autosave file.** `.name.spherecut.autosave` is one JSON document (format
  `spherecut.autosave`, its own schema 1): when it was written, the `base` it was made
  over (the project file's revision, size and FNV-1a 64 of its bytes, null for an
  untitled project), the project as its file would hold it and the history as its file
  would, their paths relative to the copy's folder. The interval runs from the first
  change not yet copied, not from a fixed tick; a focus loss copies at once. The writes
  and removals go in order on one worker thread, so a removal after a save never
  overtakes a write before it. A failed write says so once, "Unsaved changes can't be
  autosaved", and is tried again at the next interval; the next write that succeeds
  takes the notice down. An untitled project's copies go in the config folder's
  `autosave/` under a name of their own (`untitled-<pid>-<ms>-<n>.spherecut`) and a
  lock the window takes for that name, so another window tells a crash's copy from one
  still being written. A smoke run writes none.
- **7, recovery.** The copy is judged on the open's job, by its base against the file
  as loaded now: by contents, not times, which a copied folder or a clock set back
  would change. A copy made over the file as it is, with a later revision, is offered
  in a small window, "Unsaved changes", before the project opens, which says when it was
  autosaved ("14:05 UTC on 2 January 2027 (3 minutes ago)"): "Recover unsaved changes
  from 3 minutes ago" or "Discard". Recover opens
  the copy's project and history over the file's lock, unsaved, so Save writes them;
  Discard opens the file and deletes the copy. A copy made over another file (another
  project's, an untitled one's, or this project's before something else changed the
  file, an agent among them), or one this build can't read, is refused in a notice in
  words and left as it is, until the project's next autosave takes its place or Save
  removes it; a copy over an earlier state whose revision the file has reached (a
  removal missed) isn't offered and is left too. The untitled copies no window holds
  are listed once at start on a job, newest first; a notice says how many, its button
  and File ▸ Recover… opening the "Recover unsaved work" window, a row each with its
  time, Recover and Discard. Recovering one asks first about the open project's unsaved
  changes, then takes the copy's lock and reads it on a job; the project opens untitled
  and unsaved, and the copy is its own from then on.
- **7, relinking in the window.** Relink… is the bin's button for a media whose file is
  missing or changed, and the button of the missing video's notice (a sequence's
  offline clips too). It opens a small window in the manner of Save as with a path
  field, "The video's file now"; the file is probed on a job as the bin probes one and
  checked by core's `relink::relink` (the same stream, picture size and frame rate, a
  length within a frame). A mismatch is refused in the window naming each difference;
  a file whose size or first MiB differ from the media's fingerprint stands, with a
  warning notice saying it is another copy or encode. After a relink the folder its
  file is in (that folder alone, not beneath it) is searched on a job for the other
  missing media by file name and size, each found checked the same way, and those
  that pass are offered in the window, "Relink these too", as one more step, "Relink
  media". The one clip's player opens its file again whenever the one clip's media
  path changes within a project (a relink, its undo, an agent's edit the window
  synced); the sequence's players are given the new opens, and the offline notice goes
  once no clip is offline.
- **8, agents.** `edit` takes `{"op": "set_media_path", "media": M, "path": P}`, the
  file probed beneath the roots and named near the project's folder as `add_media`'s
  is, refused as it refuses one; a file that isn't the media's video is `bad_edit` at
  `edits[i].path` with core's words (no new error code), one with another fingerprint
  applies with the new warning `other_copy`, and the fingerprint is always the
  server's (a field beside the two is `bad_argument`). The reference's example points
  media 12 at `moved/cam.insv`, which the example test makes and applies and undoes
  with the others. `tools/list` is unchanged: 12,286 of 12,288 bytes, A1's 7,145 of
  7,168.
- **7, migrations.** Core's test data already held a project file of each schema 1 to
  5 (`schema1.spherecut` to `schema5.spherecut`), each tested alone; one test now checks
  that there is one for every schema up to `SCHEMA` and none past it, and that each
  opens, through the folder (with no history) and through `file::load`, to the project
  it was written from, so none was added.
- **After the review (2027-01-02).**
  - *7, recovery: older only where the file holds the copy's work.* A copy not made
    over the file as it is now is older, and left for the next copy to replace, only
    where the file provably holds what the copy held: the file's history holds the
    copy's done steps as a run ending where the copy's cursor was (the window saved
    them, an agent's steps after), or the file's project has the same contents. A
    revision the file has reached is no longer enough: an agent's three edits after a
    crash made a copy of three unsaved steps "older" and its next copy would have
    removed it.
  - *7, a copy refused is kept aside.* A copy of another state, of another project or
    one this build can't read is moved aside under the project's lock, as
    `.name.spherecut.autosave-<time>` (the time it was written, `20270102T140530Z`, or
    the time it was found for one that can't be read), with a rename that never
    replaces a file, where the project's own copies never reach it; its notice names
    it, and for one that reads offers "Open as untitled", which opens its project and
    history untitled and unsaved, the kept copy then its own copy, removed by its Save
    or a clean exit. A copy that can't be moved aside (its name too long beside its
    time, a read-only folder) is left where it is and the project isn't autosaved
    while it is there, the notice saying so.
  - *7, the worker and the exit.* The worker goes on with its queue when the window
    has stopped listening for outcomes, so a removal queued before a clean exit is
    done. A clean exit removes the open project's copy only where nothing is unsaved
    or the user answered the close ("Don't save"); an exit not asked (the window gone
    with changes) keeps it. Changes made while a save was under way are copied at
    once after it, not an interval later, the save's removal of the copy going first.
  - *7, the window's own hold.* The window's lock of a project waits, up to its wait,
    for a hold of the window's own process (its worker finishing a queued write) rather
    than refusing it as another window's; an agent's call is still refused at once
    while the window holds the lock.
  - *7, names.* A project's name may take 246 bytes, so that its history fits beside
    it, as before M5.8; its autosave needs one byte more (245), and a project whose name
    leaves no room for one opens, saves and is locked as before but isn't autosaved, a
    notice saying so once.
  - *7, relinking in the window.* The window's probe opens only what a relink compares
    (the stream at the media's stream's index, a camera pair's second lens at its
    index, the fingerprint), not the bin's rules for a file it adds, so a media made
    with Treat as equirect, an uncalibrated pair or a file under an LRV's name relinks
    as `set_media_path` relinks it. A camera's pair also needs its second lens at the
    same index, of the same size and rate as the first. The folder search asks a file
    of the media's name for its size and its first MiB's hash, the media's
    fingerprint, and follows a link to its file. A relink's warning stays while the
    media it names point where it relinked them, the one clip's file opened again or
    not, and goes with an undo. The one clip's new path is looked at on a job before
    the player is given it; a file missing there closes the last and puts up the
    missing video's notice with Relink…, as the project's open does, not the player's
    refusal. In a sequence the offline notice, once the media it named is relinked,
    names another still offline; the window opens only for a media the bin found
    offline or changed, or the players did.
  - *8, agents.* `set_media_path` opens the file as the window's probe does (the stream
    at the media's stream's index, not the one `add_media` would pick) and checks a
    pair's second lens too; nothing else `add_media` says of a file applies.
- **Left.** Times are said in UTC. The folder search looks in one folder only.
  Autosave is checked on lavapipe windows with small clips; the copy of an 8K camera
  project's history is as large as its history file, written on the worker. After the
  review: kept copies stay until opened or deleted; an agent's call right after the
  window closes a project can still be refused `project_locked` while the worker
  finishes an op; a project whose name leaves no room for a kept copy's time beside it
  (over 228 bytes) isn't autosaved while its refused copy is there, nor, for the rest
  of the session, one whose refused copy couldn't be moved aside, even once it is gone.
- **Tier 1.** After the review, about 2.8 s of libtest's time added to the everyday
  check: `never_blocks_autosave` (1.9 s), the new core tests (`project_autosave`,
  `project_relink` with its property test at 64 cases, the folder's wait for its own
  hold and the schema test, about 0.35 s), the agent's `set_media_path` test and the
  every-op example (about 0.5 s), and the unit tests. The window tests
  (`tests/autosave.rs`, nine tests, about 7 s) are a whole `Why::Cost` line of the heavy
  set.

### Amendment 9 (2027-01-02, M5.9's build)

- **3.2, schema 6 (D130).** Amendment 1 expected later slices' keys to come under
  schema 5 with a default, bumping only for a key that can't default. `Sequence.markers`
  and `Sequence.range` default, but a schema 5 build denies keys it doesn't know:
  probed at 77941e6, it refuses a file marked 5 that holds `markers` as malformed
  ("unknown field `markers`, expected one of ...", at a line and column), words that
  blame the file, and the same file marked 6 as "saved by a newer Spherecut (schema 6);
  this one reads schemas up to 5". So they take schema 6. The rule from here: a key an
  older build would meet takes a bump, whether or not it defaults. Schema 6 writes 6 on
  every save, not the lowest schema that holds the file's keys, so the number doesn't
  change with a project's contents; a file marked 1 to 5 holding either key is refused
  in words that say to mark it 6. `schema5.spherecut` is frozen and `schema6.spherecut`
  is the blessed fixture.
- **3.2 and 3.4, sequence markers and the saved range.** A sequence marker is an `id`,
  an `at` in the sequence's time and a `name`, at most 1000, sorted, none before 0; the
  range is `start` and `end`, each optional, the In before the Out and an Out at 0
  refused. Both may lie past the sequence's end, since a ripple or a lift moves the
  end; `Sequence::marked` holds the pair to the end, and an In at or past it marks
  nothing. Ops: `add_sequence_marker` (undone by `remove_marker`) and `set_range` (the
  whole pair, `{}` clearing it, undone by the pair it replaced), 33 in all;
  `set_marker`, `remove_marker` and `rename` find a sequence marker by its id, ids being
  unique in a project. No colour on a marker: not cheap in the pane or the file now.
- **6, audio tracks and links in the window.** Every tool takes an audio clip. Linked
  selection is the toolbar's Linked (Ctrl+Shift+L), on at start and not saved; Alt with
  a drag turns it the other way for that drag, and Delete follows it. Link clips (Alt+L)
  links the two clips selected and Unlink clips (Alt+U) unlinks the selection, in core's
  words where core refuses. A pair out of sync shows its offset on both clips ("+3f");
  Move into sync (Alt+S) moves each selected clip alone by its offset back, with core's
  `move_clips`, refused in words where core would clamp it, rather than slipping its
  source, which would change what it shows. +V and +A in the ruler's corner add a track;
  a track's × removes it when empty and refuses one with clips in words. The razor keeps
  core's rule and cuts a linked partner too.
- **3.2, a clip's own sound (the M5.9 review's first finding; D130).** `Clip.audio`
  (`enabled`), written only when off, is what `plan::heard` reads for a video clip: an
  insert or overwrite with its sound on an audio track turns the picture's off, and a
  link, an unlink or a `RemoveClip` leaves it, so what is heard doesn't change when a
  link does (the build's first rule left a picture out only while linked). `SetClip`
  carries `audio`; an audio clip's can't be off. A file marked 1 to 5, and its history,
  load with it off on every linked clip on a video track, as those builds heard them;
  one holding `audio` is refused. A one-clip project whose clip's sound is off isn't
  M2's shape. The window's Edit ▸ Clip's own sound sets it; agents' `set_clip`.
- **6, J and L cuts.** A roll of one side of a linked cut (Alt with the roll tool, or
  linked selection off) is core's roll with `linked` false, drawn while dragged, one
  step, labelled by what it makes: "L cut" when the sound's cut ends after the
  picture's, "J cut" when before, "Roll" when they meet again; the partner's edges are
  snap targets while a drag acts on one side. The export and the player hear the rolled
  sound through `plan::heard` with no change. Agents' `roll` with `linked` false is the
  same edit, its step still labelled "Roll"; the reference says which is which.
- **6, markers and In and Out in the window.** I and O in a sequence set the saved
  pair, one step each; an In at or past the Out takes the Out away, an Out at or before
  the In the In; Alt+X clears both in one step. The loop plays the pair, and the Export
  window opens to "In to Out" when it marks any of the sequence, exporting that part,
  else to all of it. M in a sequence adds a sequence marker at the playhead, selected;
  in a project of one clip M keeps the clip's marker. The ruler draws the markers as
  named flags: a click selects one, a drag moves it with snapping, a double click
  renames it in place; Delete takes the clips selected, else the selected marker, else
  keys. Shift+M and Ctrl+Shift+M go to the next and the previous marker (the
  sequence's in a sequence, else the clip's; Ctrl+Alt+L, a desktop's lock chord,
  avoided). Snapping takes the sequence's markers and the saved pair.
- **8, agents and `render`.** The reference gains `add_sequence_marker` and
  `set_range` with examples, which the example tests apply and undo (the edits part
  13,329 of 40,000 characters). `project`'s part `sequence` lists the sequence's markers
  in the page's span, at most 20 (`SEQUENCE_MARKERS`), with `marker_count` and
  `markers_skipped`, and the pair as `range: {start, end}`. Agents' `render` and
  `spherecut render` without a range render the saved pair, held to the end, as Export
  does, or all of the sequence when none is saved; `range: {}` and `--range ..` render
  all of it. Agents' answer says `range: {from, to, saved}` when it renders a part.
  `tools/list` is unchanged in size: 12,286 of 12,288 bytes, A1's 7,145 of 7,168.
- **3.4 and 8, one saved-range rule (the M5.9 review's second and third findings;
  D130).** `Project::saved_range` is what the window's Export and loop, agents' `render`,
  `compare`, `look` and `check`, and `spherecut render` take without a range of their
  own: the sequence's marked pair, but none for a project of one clip, which takes its
  trim (its ruler draws no sequence markers or pair, and agents' `set_range` and
  `add_sequence_marker` there warn `sequence_marks_unused`), and none for a saved In at
  or past the end, which every surface takes as all of the sequence, saying so
  (`saved_range_unused`; the Export window's In to Out says the In is past the end)
  rather than `render` refusing it while the window opened to all. `compare`'s `from`
  defaults to the saved In and takes render's answer's `{exact, seconds}`; `look`'s
  project times count from the saved In.
- **6 and 8, M in the strip, Delete's marker and the sequence part's pages (the M5.9
  review's fourth to sixth findings; D130).** With the pointer over the clip strip, or
  its last click there, M adds the strip's clip's marker at its frame in a sequence too,
  and Shift+M and Ctrl+Shift+M go to that clip's markers; elsewhere in a sequence they
  are the sequence's (the build's M added a sequence marker even over the strip, so a
  clip's marker couldn't be added in a sequence). Selecting a key lets a selected
  sequence marker go and picking up a marker lets the keys go, so Delete takes what was
  selected last, not a marker selected before the keys. `project`'s part `sequence`
  pages by whole times, clips and markers together, and every page moves on: more than
  20 markers at a page's first time are listed 20 with the rest there in
  `markers_skipped`, the one case it counts, and the next page starts after that time
  (the build's page could end where it began, `more` true, when 20 markers or a view's
  characters ran out at its first time).
- **3.3, audio-only media: M6.** Not in M5.9. `Media.video` is required and some 70
  places in the library crates read its rate, size, duration or stream. It takes a media
  of sound alone in the model with a schema bump; validation that a video track's clip
  names a media with a picture; `project_media` and `add_media` (the bin's and agents')
  making one from a file with no video stream (probe reports audio streams, and
  `media::audio` already opens any file's first decodable audio stream); the export's
  and the player's plans reading an audio clip's length from the sound; a waveform in
  the source view in place of the picture; relinking, proxies, caps and stabilize
  leaving it alone; and agents' `probe`, `project` and `check` saying so.
- **Left.** Audio-only media (M6). A marker has no colour; a sequence has one saved
  range; a sequence marker is renamed on the ruler, not in the inspector.
- **Tier 1 (after the review; its seventh finding).** About 1.7 s added to the everyday
  check by the slice and its review, under the review's 2.5 s, with and without the new
  tests on one build: agents' `render` 0.3 s, the CLI's `render` about 0.5 s, playback's
  `sequence` 0.3 s, export's `sequence` about 0.2 s, agents' `cut` 0.1 to 0.2 s, core's
  `project_edits` 0.15 s, the rest within their noise. The build's 2.5 s was low, and the
  review's tests took it to about 4.8 s; so agents' `render` tests copy one clip written
  once for the binary (its everyday part 15 to 17 s before, 3.5 to 3.7 s after), the saved
  range's compare and look are a named `Why::Cost` line of the heavy set, the CLI's
  saved-range rule is a unit test with one process run left, and the export's J and L
  test renders 18 frames. The window tests (`tests/tracks.rs`, five tests, about 13 s)
  are a whole `Why::Cost` line of the heavy set.

## 1. Summary

M2 built the project model with room for many sequences, tracks and clips but holds it
to one sequence, one video track and one clip at 0 [code: `validate.rs:168`, `:275`,
`:278`, `:369`]. M5 lifts those limits and builds everything that has to understand a
sequence of clips: the edits (insert, overwrite, ripple, roll, slip, slide, razor), the
export and `render` of a cut sequence, playback across cuts, a multi-track timeline in
the window, a media bin, JKL shuttle and a remappable shortcut map, autosave and crash
recovery, relinking, audio tracks with J and L cuts, transitions, speed changes and
nested sequences.

The order puts the cut first: by M5.4 an agent, `spherecut render` and the export can
make a film of several clips from several files; by M5.6 Pat can cut one in the window.
Transitions, speed and nesting come after, each a slice that stands alone.

Three things M5 leans on and must not break: the single-clip reframer (PROMPT.md: "a
fast single-clip reframer mode built on the same data model") stays the way a lone file
opens; export matches preview, held by the same render code and tests; and every edit
is an `Edit`, undoable, and reachable by agents (D23).

## 2. What M5 builds on [code]

- **Model.** `Project { media, sequences, targets }`, `Sequence { rate, output, export,
  tracks }`, `Track { kind: Video, clips sorted by (at, id) }`, `Clip { media, source:
  Range, at, markers, view: ViewAnim }`. `AddClip` and `RemoveClip` are built in
  `apply_one` (edit.rs:538-568) and refused afterwards by `validate`. One id counter,
  ids never reused; `apply` is all or none and raises the revision by one per list.
  Schema 4 (file.rs:46); migrations work on the JSON value before the typed parse
  (`check_sources`' table).
- **Export.** `job::prepare` builds `FramePlan::new(clip.source, sequence.rate)`, one
  trim mapped to output frames; `pipeline::run` probes one media, opens its decoders
  once, seeks once and decodes straight through; one `Look`; one audio feed (Copy or
  AAC) over one trim.
- **Playback.** `Player` (player.rs:693) opens one file (`open_with` tears everything
  down and clears the cache and slots), runs one decode worker per stream of that file,
  an upload thread into 3 to 6 GPU slots, and audio as the master clock. `PlaySpan`
  keeps play inside the trim. No rate other than 1x, no reverse play, no handoff
  between files. A proxy switch is a full reopen done by the app.
- **Window.** The strip (timeline.rs, 549 lines) draws markers, the scrub bar and three
  key lanes over the whole clip, with no zoom. The D53 prototype (proto.rs, 1,744 lines,
  `--timeline-proto`) drew 500 clips on 6 tracks with zoom, pan, ruler, snapping and
  ripple at 99.8 to 100 % presented on odin, and its painting, view mapping and perf
  harness are reusable; its model (f64 seconds) is not. Shortcuts are hard-coded in
  `AppState::keys` (app.rs:1726) and written again as strings in menus and tooltips.
  Files open only from the Files pane; no drag and drop, no recent files. Settings
  persist through eframe (`spherecut-settings`).
- **Agents.** `edit` already takes `add_clip` with `at` in sequence frames. `tools/list`
  is at 12,283 of 12,288 bytes: a new tool parameter needs wording taken out elsewhere;
  new edit kinds cost characters in the `project` reference (6,504 of 40,000), not list
  bytes.
- **Save.** `ProjectFolder` writes the project and its history through temp files and
  renames, under an `flock` with a holder record; an `Identity` refuses a save over a
  changed file. No autosave, no recovery file, no edit that changes a media's path.

## 3. The timeline model (`core::project`, schema 5)

### 3.1 What a sequence is [design, D120]

- A sequence has video tracks and audio tracks, in order; the first video track is the
  bottom of the stack. A frame of the sequence shows the topmost video clip under the
  playhead (M5 has no compositing of opaque clips beyond transitions; titles and
  overlays are M7). Audio tracks and the audio of every video clip under the playhead
  are summed (gain and pan are M6).
- Clips on one track never overlap: `[at, at + length)` intervals are disjoint. A gap
  is black (or the 360 fill, as M3.20's caps fill) and silence.
- A clip's length in the sequence is its source range divided by its speed (3.5), in
  the sequence's frames: `at` and every edge lands on a frame of `sequence.rate`
  [design]. Sources at other rates show the source frame whose span covers the
  sequence frame's start (as the export's `FramePlan` does today for the one clip).
- The sequence's duration is the last clip's end on any track.
- A clip's keys, markers and view stay in the clip's source time, as M2 has them, so
  moving a clip carries its reframing with it and slipping moves the picture under the
  keys (the keys follow the source). [design; the alternative, keys in sequence time,
  would break every M2 project's meaning.]
- `Clip` gains `link: Option<LinkId>`: a video clip and the audio clip cut from the same
  media at the same time share a link, and edits move linked clips together unless the
  edit says otherwise (J and L cuts trim one side alone, 3.4).

### 3.2 Schema 5 [design]

New keys, each written by schema 5 and refused in older files by `check_sources`:
`Track.kind` gains `audio`; `Track.name`, `Track.muted`, `Track.locked`; `Clip.link`,
`Clip.speed` (3.5), `Clip.audio` (`enabled`, for a video clip whose sound is lifted to
an audio track); `Sequence.markers` (sequence-time markers, beside the clip's);
`Sequence.transitions` (3.6); `Clip.nested` (3.7, a clip whose source is another
sequence, `media` then absent). A schema 1 to 4 file migrates with nothing rewritten:
one video track, one clip at 0 is a valid schema 5 sequence. The window and agents
write schema 5 from the first save after opening.

### 3.3 Validation [design]

`validate` drops the four M2 limits and gains: clips on a track disjoint and sorted;
every edge on the sequence's frame grid; a clip's source range inside its media (or
nested sequence) and at least one sequence frame long; links pair exactly one video
and one audio clip from the same media; a transition sits on one cut between two
adjacent clips on one track with enough handle on both sides (3.6); no sequence nests
itself, directly or through another (a cycle check over `Clip.nested`); at most
`limits::SEQUENCES` = 64, `TRACKS` = 16 a kind, `CLIPS` = 10,000 a sequence [design:
bounds that keep validate linear and the file human-sized].

### 3.4 The editing operations (`core::project::timeline`) [design, D121]

Each NLE operation is a pure function from `(&Project, arguments)` to `Vec<Edit>`, the
list `apply` makes one undo step of. No new primitive is needed for most: `AddClip`,
`RemoveClip`, and two new primitives, `SetClip { clip, at, source, track }` (move or
trim one clip, the inverse its old values) and `SetLink`. The operations:

| Operation | What it does | Edits |
|---|---|---|
| overwrite(media or clip range, track, at) | lays the range over whatever is there: clips under it are trimmed, split or removed | SetClip, RemoveClip, AddClip (split = SetClip + AddClip with copied keys) |
| insert(range, track, at) | splits at `at`, pushes everything after `at` on every unlocked track right by the length | the same, plus SetClip per pushed clip |
| razor(at, tracks) | splits every clip under `at` on the given tracks; linked partners split too | SetClip + AddClip |
| lift / ripple delete(clips) | removes clips; ripple closes the gap on every unlocked track, refusing if another track's clip would collide | RemoveClip, SetClip |
| trim(edge, delta) | moves one edge; ripple trim shifts what follows | SetClip |
| roll(cut, delta) | moves a cut: one clip's out and the next one's in together | 2 × SetClip |
| slip(clip, delta) | moves the source range under a fixed clip | SetClip |
| slide(clip, delta) | moves a clip between its neighbours, trimming them | 3 × SetClip |
| move(clips, track, delta) | moves a selection; overwrite at the landing place | as overwrite |

Rules shared by all: locked tracks are never touched; an edge that would run past its
media's end or start is clamped and the result says by how much (the window shows the
clamp, agents get it in the answer); linked partners follow unless the call says
`unlinked` (J and L cuts are a trim of one partner alone); snapping is the window's
(it chooses `delta`), never the model's. A split copies the clip's keys, markers and
view into the new clip with fresh ids, so both halves look as the whole did.

**Property tests** (100,000 cases before merge, as the push rule asks): every operation
keeps `validate`; apply then undo restores the project exactly (`same_content`);
ripple insert of length L then ripple delete of the same clip restores every other
clip; roll, slip and slide never change the sequence's duration or another clip;
razor then join (a test helper) restores the clip; the frame a sequence shows at time
t after razor equals what it showed before (the picture doesn't change under a cut).

### 3.5 Speed [design, D126]

`Clip.speed`: `Constant(Rational)` (0.1x to 16x, negative refused in M5) or
`Remap(KeyTrack<Rational>)`, a time-remap curve from clip-local sequence time to source
time, monotonic (validated), keyed with M2's keys and easing. The clip's length is its
remap's inverse at the source range's end. Frame blending: a sequence frame between two
source frames mixes them by the fraction (render's blend pass, 5.5); `Nearest` is the
other choice. Audio per clip: `Stretch` (pitch preserved, 3.5.1) or `Mute`; above 4x
or under 0.25x it mutes whatever the choice.

3.5.1 Pitch-preserved stretch is WSOLA written in `spherecut-audio` (no new
dependency; a phase vocoder is the fallback if WSOLA's artefacts on speech at 0.5x
fail the listening row), with a Tier 1 test on synth tones: frequency within 1 % and
duration within one block at 0.5x, 0.75x, 1.5x and 2x.

### 3.6 Transitions [design, D127]

`Sequence.transitions: Vec<Transition { id, track, cut: (ClipId, ClipId), length,
align: Centre | Start | End, kind }>`; `kind` one of `Crossfade`, `Dip { colour }`,
`Spin { axis, turns }`, `WhipPan { direction }`, `TinyPlanetZoom`. The 360-specific
ones act on the sphere, not the frame: spin turns the outgoing sphere about the axis
while crossfading, whip pan turns both spheres by a large angle with motion blur (M2's
sub-frame shutter) and cuts at the middle, tiny-planet zoom morphs the outgoing view to
stereographic at 360° FOV and the incoming one out of it (M2's projection morph).
Transitions work in flat and 360 output (for 360 output the view-dependent ones act on
the output sphere's orientation). Audio crossfades under any transition, equal power.

### 3.7 Nested sequences [design, D128]

A clip whose `nested` names another sequence shows that sequence's frames through its
own view (a nested 360 sequence is a sphere; a nested flat sequence is refused as a
source in M5, since reframing a flat picture isn't defined yet [design, revisit in
M7]). A new sequence is made from a selection ("Nest"), replacing the selection by one
clip. Export, playback and agents all resolve a nested clip by recursion with the
cycle check of 3.3.

## 4. Export, `render` and `frame` of a sequence (`spherecut-export`) [design, D122]

- **The plan.** `SequencePlan` replaces `FramePlan` for the export: output frame n maps
  to a `Shot` list, topmost video first: `Gap`, `Clip { clip, media, source_time }` or
  `Transition { out: Shot, in: Shot, t }`. Built once from the project; a Tier 1
  property test compares it with a naive evaluator frame by frame.
- **Decoders.** A pool keyed by (media, streams): each decoder seeks exactly at a shot's
  first frame and decodes on while the shots stay on it; a cut to another range of the
  same media seeks (a cut forward within 2 s decodes through instead [guess: measure]).
  The next clip's decoder opens and seeks one cut ahead on its own thread, so a cut
  costs no stall in the encode. Each media keeps its own probe, refusal, caps, stabiliser
  and pair setup (today set once in `pipeline::run`); a refusal names the clip.
- **Render.** One `Look` per clip (its view in its source time); gaps render the fill;
  transitions render both shots and blend (5.5). A sequence whose clips have different
  sizes or bit depths renders each through its own source binding; the output is the
  sequence's.
- **Audio.** A sequence with one clip and Copy keeps today's copy. Anything else decodes
  every clip's audio (and audio tracks'), resamples to 48 kHz, applies speed (3.5.1),
  sums, crossfades at transitions, and encodes AAC; first-order ambiX stays four
  channels with SA3D when every source is ambiX, else the sum is stereo and the export
  says why. [Copy across files can't splice different codecs' packets cleanly.]
- **Check.** `check::Expected` from the sequence's duration; the file is checked as
  today before it appears.
- `spherecut render` and `frame --project` take any sequence (`--sequence <id or name>`,
  default the first); `--range` becomes a sequence range. `MEDIA_OFFLINE` names the
  clip and points at relinking (3.9).

## 5. Playback of a sequence (`spherecut-playback`) [design, D123]

### 5.1 A/B players

The engine stays a player of one file; a new `SequencePlayer` in `playback` drives two
`Player`s, A and B. One shows the current clip; the other has the next clip's file open
and paused, seeked exactly to its first frame. At the cut, the presenter switches to
the other player's slot in the same UI frame and the clock carries on from the
sequence time; the finished player then opens the clip after. Within one media
(a razor cut, a slip), the same player seeks instead, exact, started early by the
cache's ahead window [guess: whether a seek inside the ahead window is free needs
measuring on odin].

Why two players rather than a multi-file engine: the engine's open, epoch and cache
logic is the best-tested part of the code (D85's liveness fixes), and a per-file
player keeps every one of those tests meaning what it did. The cost is GPU slots: two
locked X5 pairs hold 12 slots [guess: memory at 8K is about 2 × 6 × 50 MB; measure on
odin and huginn before fixing `SURFACE_CAP`]. A proxy (LRV) halves it, and the viewer
plays proxies by default (Pat's choice, M3.14 Q3).

**Gate (Tier 1, synthetic):** a sequence of 20 clips cut from 3 files at 1 to 3 s,
played through on lavapipe: no frame shown twice or skipped at any cut beyond the
frames the clock moved past while the cut's frame uploaded, measured as today's
pacing tests do. **Tier 2 on odin:** the same on clips 8 to 10 stitched, 8K and LRV.

### 5.2 Audio across cuts

The audio master clock moves to the sequence: a `SequenceAudio` decoder in the audio
thread reads ahead across cuts (it knows the plan), mixes every clip and audio track
under the playhead into the ring, and the two video players follow its clock. Each
`Player` opens with audio off. This is the one real change to the audio glue.

### 5.3 Transitions in the viewer

During a transition both players show (each in its own slots) and the viewer's
projection pass draws both shots and blends them (5.5), the same code as export.

### 5.4 JKL and audio scrub [design, D124]

`Clock` gains a rate: `set_rate(Rational)` with play at 1, 2, 4, 8x forward and
−1, −2, −4, −8x reverse, and ½x as Shift+J/L. Forward above 1x drops frames the
decoder can't keep up with (the existing `catch_up`); audio plays above 1x only at 2x
with pitch preserved through 3.5.1's stretch, otherwise mutes. Reverse play decodes
GOP by GOP backwards into the cache (the worker's back-step path, extended to a run),
audio muted. Audio scrub: while scrubbing, 40 ms grains at the scrub position, faded,
play through the audio ring each time the position moves (muted in reverse past a
speed). K+J and K+L step a frame; K held with J or L plays at ¼x.

### 5.5 The blend in the projection pass

Render's projection pass gains an optional second source binding and a `Blend { kind,
t, ... }` uniform: crossfade, dip, and the spin and whip pan rotations apply to one
source's view; frame blending (3.5) uses the same pass with both sources the same media
at adjacent frames. The CPU reference renderer gains the same, and the goldens and the
export-matches-preview tests cover a crossfade and a frame blend.

## 6. The window (`spherecut-app`)

### 6.1 The timeline pane [design, D125]

A new `Pane::Timeline` below the viewer (the default layout gains a bottom row; saved
layouts get it through `with_every_pane`), built from the D53 prototype's view, ruler,
clip painting and snapping over core's `Time` and the project's sequences. It shows
tracks (video above audio, names, mute, lock), clips with the media's name and
thumbnails at their ends, audio clips with waveforms (computed by a job per media,
cached in the config folder), links, transitions, sequence and clip markers, the
playhead, and In and Out. Zoom about the pointer (Ctrl+wheel, `+` `-`), pan (wheel,
Shift+wheel), zoom to fit (`\`). The M2 strip stays in the viewer's bar as the key
lanes of the selected clip, still the reframer's tool.

Tools: select (V), razor (B), ripple trim (R; "reset view" moves to Shift+R, 6.3),
roll (N), slip (Y), slide (U); drag with the select tool moves clips and trims edges,
Alt inverts linking. Snapping (S toggles) to cuts, markers, the playhead and In and
Out, within 8 points. Delete lifts, Shift+Delete ripple-deletes. Every gesture is one
`Gesture` step in the history, previewed while dragged as the strip does.

A lone file opened from the Files pane still opens as M2's untitled single-clip
project, in the reframer layout; adding a second clip shows the timeline pane.

### 6.2 The media bin

`Pane::Bin` replaces nothing (Files stays the way to browse folders): the project's
media, as a grid or a list, each with a thumbnail, name, duration, size, rate, camera
and model (M3's detection), proxy status, and offline state; search by name and
camera. Add media from the Files pane (a button and a drag to the bin) and from drag
and drop onto the window (`dropped_files`). A double click opens the media in the
source view (the viewer in source mode, its own In and Out), from which `,` inserts
and `.` overwrites at the timeline's playhead, on the targeted tracks, or drag to the
timeline. The probe panel is the Info pane, fed by the bin's selection.

### 6.3 The shortcut map [design, D124]

An `Action` enum lists every window action (docs/agents.md's table and the timeline's
new ones); `Keymap` maps chords to actions, defaults a standard NLE set (JKL, I O, `,`
`.`, V B N Y U, Ctrl+K for razor at the playhead, Up and Down for the previous and next
cut, M for marker), stored in `Settings` with a Shortcuts page to remap, conflicts
refused. `keys()`, the menus' `shortcut_text` and the tooltips all read it. A test walks
every `Action` and checks it is reachable and described, which closes docs/agents.md's
"until M5's shortcut map" note (the list is then generated from the enum).

### 6.4 Recent files

File ▸ Open Recent, the last 10 projects and media, in `Settings`.

## 7. Projects: autosave, recovery, relinking, migrations [design, D129]

- **Autosave.** Every 60 s while dirty and on losing focus, the window writes the
  project and history to `.name.spherecut.autosave` beside the file (an untitled
  project: the config folder's `autosave/`), through the same temp file and rename,
  under the lock it already holds. It never touches the project file: Save does.
- **Recovery.** On open, an autosave newer than the project file (by its recorded
  revision and the file's identity) offers "Recover unsaved changes from <time>" or
  "Discard"; at start the window lists untitled autosaves left by a crash. A clean
  exit or Save deletes the autosave.
- **Relinking.** A new edit `SetMediaPath { media, path, fingerprint }` (undoable; the
  file is probed and must match the media's `MediaVideo`; a fingerprint that differs is
  allowed with a warning, as a re-export of the same clip may). The bin's offline items
  offer Relink…, and a relink searches the chosen folder for the other offline media by
  name and size. Agents get `set_media_path` in the `project` reference.
- **Migrations.** Schema 5 as in 3.2; the test suite keeps one file of every schema
  (1 to 5) and checks each opens to the same project as its fixture.

## 8. Agents (track A)

New `edit` ops in the `project` reference (characters, not list bytes): `insert`,
`overwrite`, `razor`, `lift`, `ripple_delete`, `trim`, `roll`, `slip`, `slide`,
`move_clips`, `link`, `add_track`, `set_track`, `add_transition`, `set_transition`,
`remove_transition`, `set_speed`, `nest`, `set_media_path`, `add_sequence`. Each takes
ids and times in sequence frames, as `add_clip` does, and answers with the clamps.
`render`, `look` and `compare` gain an optional sequence where needed; the 5 free bytes
of `tools/list` won't hold a new parameter, so the words it takes come from trimming
existing descriptions [design; if that fails, raise `MAX_LIST_BYTES` to 13 KiB with a
decision, since agents' context has grown since A1]. `project` part `sequence` lists
tracks and clips with their sequence times.

## 9. Proxies

M3.14 plays an X5 take's LRV. M5 adds background proxies for any other file too big to
play (over 4K or long-GOP at over 60 fps, [guess: thresholds measured on odin]):
short-GOP (1 s) H.264 at 1920 × 960 for equirect, encoded in **software** (D81: every
AMD VA-API encoder on odin's stack is unsafe; VA-API proxies return only when D81's
conditions lift), in the config folder's `proxies/` keyed by the fingerprint, built by
the jobs pane at low priority and paused while playing (as the export is, D56). The
toggle is View ▸ Proxies (M3.14's, now covering both). Export always reads originals
(M3.14's rule, already tested).

## 10. Slices

| Slice | What | Needs |
|---|---|---|
| M5.0 | this plan, PLAN.md's M5 criteria refined, D120 to D129 recorded, the M5 entries in PROGRESS | nothing |
| M5.1 | schema 5, validation, `timeline` operations and their property tests, `SetClip`, `SetLink`, tracks (video and audio) in the model | M5.0 |
| M5.2 | export and `render` / `frame --project` of a sequence: `SequencePlan`, the decoder pool, per-media setup, audio across cuts (AAC), the check | M5.1 |
| M5.3 | agents: the new `edit` ops, `project` part `sequence`, `render` of a sequence; tools/list kept in budget | M5.1, M5.2 |
| M5.4 | playback: `SequencePlayer` (A/B), `SequenceAudio`, pacing gates across cuts | M5.1 |
| M5.5 | the timeline pane: tracks, clips, ruler, zoom and pan, selection, the tools, snapping, thumbnails, waveforms job | M5.1, M5.4 |
| M5.6 | the bin, the source view, insert and overwrite from it, drag and drop, recent files | M5.5 |
| M5.7 | the shortcut map and Shortcuts page; JKL shuttle (rate in the clock, reverse play), audio scrub | M5.4 |
| M5.8 | autosave and recovery, relinking, the schema fixtures | M5.1 |
| M5.9 | audio tracks and links in the window, J and L cuts, sequence markers | M5.5 |
| M5.10 | transitions: model, the blend pass (GPU and CPU reference), export, viewer, the five kinds, agents | M5.2, M5.4 |
| M5.11 | speed: constant and remapped, frame blending, WSOLA stretch, the remap curve in the curve editor | M5.10 (blend pass) |
| M5.12 | nested sequences | M5.2, M5.4 |
| M5.13 | background proxies for non-camera files | M5.4 |
| M5.14 | fresh review of M5, fix round; odin's rows (pacing across cuts, the timeline at scale, JKL, proxies); PLAN boxes ticked | all |

M5.1 to M5.4 give Pat a cut film by agent or CLI; M5.5 to M5.9 give the window; M5.10
to M5.13 are the rest of PLAN's list. After M5.6, Pat's 0.1 edit can be a cut of
several takes.

Each slice: build on its own branch `m5/<name>` from main, a fresh review, fix round
(nits skipped, as proposed 2026-12-10), the push rule's gates (check --merge, props at
100,000 for new or touched property tests, compat on 8.1.3 and 9.0.2), odin rows by
Remote Control when the slice touches the GPU, decode or the window, one odin job at
a time, agreed with the M3 thread (which may pick up M3.12 when takes 14 and 15
arrive). Tier 1's 700 s total holds: a new test of 10 s or more is a heavy-set line.

## 11. Decisions to record (DECISIONS.md, at M5.0)

- **D120** The sequence model: tracks, disjoint clips on a frame grid, keys in source
  time, links; limits.
- **D121** NLE operations as pure functions to `Edit` lists, two new primitives.
- **D122** The export's `SequencePlan` and decoder pool; audio across cuts re-encodes.
- **D123** Playback of a sequence by two players (A/B) and a sequence audio clock.
- **D124** The shortcut map; JKL rates, reverse play, audio scrub.
- **D125** The timeline pane from the D53 prototype's drawing; the M2 strip kept as the
  selected clip's key lanes.
- **D126** Speed: constant and remap curves, frame blending, WSOLA in our own code.
- **D127** Transitions on the cut, with the 360 kinds acting on the sphere.
- **D128** Nested sequences, 360 only in M5.
- **D129** Autosave beside the file, recovery on open, `SetMediaPath`.

## 12. Risks, most serious first

1. **GPU memory for A/B at 8K.** Two locked X5 pairs may not fit in the slots' budget
   on huginn's shared memory or odin's 8 GB. Mitigation: measure in M5.4 before fixing
   the design; fall back to proxies (default anyway) or to one player with an early
   open of the next file, accepting a short hold at a cut between masters.
2. **Cuts in exported audio.** Resampling and summing many files must keep sync to a
   sample across a long sequence; the plan's times are rational, the audio's positions
   integer samples, so each clip's first sample is rounded once from its exact start
   and never accumulated [design]; a Tier 1 test sums 50 clips and checks the clicks
   at each cut against a reference.
3. **The timeline's cost at scale.** D53 drew fake clips; real ones have thumbnails and
   waveforms. D53's revisit condition applies: a Tier 2 `gui_timeline` row on odin at
   500 clips must stay at D53's numbers.
4. **tools/list's bytes.** Handled in M5.3 by wording or a recorded raise.
5. **Reverse play on long-GOP HEVC at 8K.** May not reach real time; JKL reverse then
   plays at what it reaches and says so; proxies make it easy.
6. **Scope.** PLAN's M5 is the largest milestone yet. The order above keeps each slice
   usable on its own, so stopping after any slice leaves the app working.

## 13. Not in M5

Gain, fades, keyframed volume, pan, loudness, ambiX decode steered by the view (M6);
titles' content and effects (M7; M5's title tracks are not built, since a title track
without titles has nothing to show: they come with M7's titles, amendment to PLAN at
M5.0); multicam sync by waveform and optical-flow interpolation (M9); compositing of
more than the topmost clip apart from transitions.

## 14. Questions for Pat

None block the start; each has a working default used until Pat says otherwise.

1. Keys stay in the clip's source time (moving or slipping a clip carries its
   reframing with its picture). Default: yes.
2. A sequence's default rate is its first clip's; clips at other rates show the nearest
   earlier frame, no blending. Default: yes.
3. Default shortcuts follow the common NLE set (JKL, I/O, `,` insert, `.` overwrite,
   B razor, V select), which moves "reset view" off R to Shift+R. Default: yes.
