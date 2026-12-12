# Your first edit: an X5 clip to a private YouTube 360 upload

*0.1 is the day Pat takes one real X5 clip through Spherecut to a
private YouTube upload that plays as 360 (DECISIONS D82). These are
the steps, written on 2026-12-11 after a dry run of them on clip 8
([research/v01-dry-run-2026-12.md](research/v01-dry-run-2026-12.md)).
Where something on screen differs from a step, note it: that is what
the run is for.*

## Before you start

- odin, on main from 2026-12-11 or later: `git pull`, then `cargo build
  --release`.
- A new X5 clip, its `.insv` and the `.lrv` beside it, copied off the
  card into a folder of their own, such as `~/Videos/x5`. A minute or
  less is plenty.

## In the window

1. **Open it**: `./target/release/spherecut ~/Videos/x5/VID_…_00_0NN.insv`.
   It opens stitched. With the LRV beside it, the viewer plays the LRV
   and the export reads the master. The Stitch tab's Exposure line
   starts on Auto and analyses the clip while the viewer is paused.
2. **Look around**: drag the picture. A seam may show, because the X5's
   geometry is provisional until takes 14 and 15 (M3.12), and the
   stand shows straight down until the nadir cap (M3.20). Both are
   known.
3. **Trim**: go to where it should start and press I, then to where it
   should end and press O. The Inspector tab's Trim shows the times.
4. **Make it 360**: Inspector tab ▸ Output ▸ under 360, "360, 7680 ×
   3840". YouTube shows a part of the sphere at a time, so 7680 looks
   sharper there; 3840 has a quarter of the pixels and exports faster.
5. **Choose the front**, what a viewer sees first: the Inspector's
   Front yaw, or a click on the Sphere tab where it should face. View ▸
   Preview the 360 output shows the file as it will export.
6. **Level it, if you like**: Stabilize tab ▸ Follow heading levels the
   horizon and smooths the camera's turns. It hasn't been tried on your
   takes yet (M4.10), so leave it Off if it looks wrong.
7. **Save**: Ctrl+S.
8. **Export**: Ctrl+E. Output reads "360, 7680 × 3840". Set Codec to
   H.264: a 360 output starts on HEVC, but YouTube recommends H.264 and
   it encodes faster in software. Leave Quality High, Encoder Auto (on
   odin that is software, D81), Audio Copy and Range the trim. Give it
   a name (the folder is shown under it) and Start. It goes fastest
   with the viewer paused. At 7680 an H.264 file runs to about 1.8 GB a
   minute at most (its rate cap, 240 Mb/s). The notice at the end may
   say that H.264 at this size needs level 6 and that HEVC plays more
   widely: that is about playing the file itself on other devices, so
   keep the H.264 file for the upload (if YouTube refuses it, export
   again in HEVC and say so).

On 2026-12-11 the cloud box rendered a second of clip 8 at 7680 in
both codecs: each passed the check below, H.264 at level 6.1 and HEVC
at about two thirds of the size, with `check` advising H.264. On
2026-12-12 the window's own export ran there too, under a virtual
display: two seconds of clip 8, stitched, at 360 7680 in the window's
HEVC, passed the same check.

## Check the file

In the file's folder:

```sh
spherecut call check '{"file": "NAME.mp4", "target": "youtube_360"}'
```

Look for `"pass": true` in its `result`, with each of the eight rules
`"ok": true`. The `"ok": true` at the top only says the check ran: a
file that fails it prints that too.

## Upload

YouTube Studio ▸ Create ▸ Upload videos ▸ the file, with Visibility
set to Private. YouTube can take up to an hour to show the 360 player;
until then the video plays as a flat, stretched picture. Then play it
in the YouTube app on a phone, or on a headset, and drag or turn to
look around.

## Then say how it went

- Did it play as 360?
- Could you see a seam? Where (the time, and which way you were
  looking)?
- How long the export took, and the file's size.
- Anything that was unclear or got in the way.

When it plays as 360, that is 0.1, and main gets the tag.
