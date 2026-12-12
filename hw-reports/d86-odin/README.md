# D86's owed rows on odin: the scripts

D86 (2026-12-11) changed two things only odin can check: rung 4 and
rung 5 on the hardware adapter are held to lavapipe by
`compare::AcrossDrivers`, each with a lens turned 0.05° as a control
that must fail, and H7 compares the CLI's and agents' files of clip 8
by their pictures instead of byte for byte. These scripts run both, at
main, measure only.

- `run.sh`: builds `spherecut` in release, runs
  `cargo xtask hw-test --no-tier1 --only tier2_export::rung4_on_the_hardware_adapter --only stitch::rung5_on_the_hardware_adapter`
  (`--no-rungs` leaves that out), then `h7.py` on clip 8, and copies
  the reports (not the MP4s) to
  `hw-reports/m3stack-70bf6c3d/d86-<commit>/`. Started under `setsid`
  so `guard.sh` can stop its process group.
- `guard.sh`: every 3 s, reads the kernel log a `journalctl -k -f`
  watcher writes and stops the run at the first amdgpu fault, timeout
  or reset (the pattern widened after 2026-12-10's display-engine
  crash).
- `h7.py`: makes clip 8's two projects through agents' `project` and
  `edit` (flat 16:9 at 2160 turned 90° in yaw onto the side seam, and
  360 at 3840), renders each with `spherecut render` and through
  `spherecut mcp` (`agent_render.py`, the M3.11 script), and compares
  them with agents' `compare` at D86's 24 frames, ⌊(2i + 1)·n/48⌋,
  asking again for the frames a partial answer leaves out: the CLI's
  file against the agents' at least 40 dB of luma PSNR at every frame
  (inf passes), each file against its project above 40 dB. SSIM and
  FFmpeg's `psnr` over every frame are recorded, not held.
  `--to SECONDS` renders only the clip's first seconds (a dry run).

Tried on the cloud box (lavapipe, debug build at 2a6d476) on clip 8's
first 2 s (60 frames) on 2026-12-12: every step ran; the CLI's and
agents' files were one file in both kinds (24 of 24 frames inf, md5
equal); against their projects the flat files read 42.95 dB at worst
and the 360 files 41.26 dB (frame 1, as D86 records for lavapipe),
SSIM 0.97758 and 0.96957 at worst; the project comparisons took 5 to 7
calls each (a call measured 1 to 8 of the frames before its 50 s ran
out, fewer as the frames lay later in the clip), the file comparisons
3 (7 to 9 frames a call).
