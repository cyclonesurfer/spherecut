# One rendered frame, run to run (4624000)

`spherecut frame --project … --frame N` on clip 8's projects, from the release build at 4624000.

**Every run gave the same PNG:**
- 360: frames 1, 2, 3 and 30 at 3840×1920, three runs each.
- 360 with `--decoder software`: frames 1 and 2, three runs each. These are byte-identical to the Vulkan-decoded ones.
- Flat yaw 90: frames 1 and 2, two runs each.

No two PNGs of one frame differ, so there are no comparison lines and no differing pairs to keep. One PNG of each kind is kept here as a sample. fr-md5.txt has every md5, and fr-run.log has each run's exit and time.
