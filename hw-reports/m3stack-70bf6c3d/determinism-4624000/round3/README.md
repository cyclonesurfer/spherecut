# Round 3: x264's rate cap and threads (4624000)

No kernel line appeared, and every run exited 0.

## (a) The encoder alone

Plain FFmpeg on the CPU re-encoded round 2's `nodcc-1.mp4`. It used the export's x264 settings: `-preset medium -crf 18 -g 29 -x264-params open-gop=0 -pix_fmt yuv420p`, with no audio.

| set | extra | md5 | wall |
|---|---|---|---|
| x-cap-1 | `-maxrate 67500000 -bufsize 135000000` | `09489ab2fb70ea9d9eed55bf874d4f0c` | 8.1 s |
| x-cap-2 | the same | `6d71308d311715589a32aad8b41f76a7` | 8.1 s |
| x-cap-3 | the same | `09489ab2fb70ea9d9eed55bf874d4f0c` | 8.0 s |
| x-cap1t-1 | the cap plus `-threads 1` | `1b65bb00499695c2217420d6f1ccc040` | 57.2 s |
| x-cap1t-2 | the same | `1b65bb00499695c2217420d6f1ccc040` | 57.2 s |
| x-nocap-1 | none | `4b16726742e6d4c7b2410be92af0eea0` | 8.0 s |
| x-nocap-2 | none | `4b16726742e6d4c7b2410be92af0eea0` | 8.0 s |

**Result:** with the cap and the default threads, the files differ (run 2 differs from runs 1 and 3). With one thread, or with no cap, they're identical.

## (b) The export pinned to one CPU

The export was `taskset -c 0 spherecut render clip8-360.spherecut --range 0..150f`. It decoded on Vulkan Video and encoded with libx264. Each run made 150 frames of 42,292,766 bytes.

| run | md5 | elapsed | wall |
|---|---|---|---|
| one-1 | `5dc834d38bc10664798842e1ccebef87` | 68.7 s | 70.2 s |
| one-2 | `5dc834d38bc10664798842e1ccebef87` | 68.4 s | 70.2 s |
| one-3 | `5dc834d38bc10664798842e1ccebef87` | 68.2 s | 69.2 s |

**Frames that differ between runs:** 0 for each pair (1 against 2, 1 against 3, 2 against 3).
