# iso2

insv: target/hw-media/pair-hevc8-2880-2997-noisy-20s.insv
5.7K clip: target/hw-media/hevc8-5k7-30fps-noisy-20s.mp4
render node: /dev/dri/renderD128
kernel 7.3.4-200.fc44.x86_64, ffmpeg version 8.1.3 Copyright (c) 2000-2026 the FFmpeg developers

| stage | run | start (UTC) | exit | wall s | kernel lines |
|---|---|---|---|---|---|
| 1 decode both lenses | 1 | 06:39:34 | 0 | 10.0 | none |
| 1 decode both lenses | 2 | 06:39:44 | 0 | 11.0 | none |
| 1 decode both lenses | 3 | 06:39:55 | 0 | 11.0 | none |
| 2 hstack h264_vaapi | 1 | 06:40:06 | 137 | 9.0 | 2026-12-09T22:40:08.713540-08:00 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State<br>2026-12-09T22:40:08.737910-08:00 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed<br>2026-12-09T22:40:08.738261-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created<br>2026-12-09T22:40:08.738544-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data<br>2026-12-09T22:40:08.738813-08:00 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=197527, emitted seq=197528<br>2026-12-09T22:40:08.739096-08:00 odin kernel: amdgpu 0000:0c:00.0:  Process ffmpeg pid 101060 thread ffmpeg:cs0 pid 101064<br>2026-12-09T22:40:08.739337-08:00 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset<br>2026-12-09T22:40:08.961537-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n<br>2026-12-09T22:40:09.208539-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x00000280 != 0x00000240n<br>2026-12-09T22:40:09.454537-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n<br>2026-12-09T22:40:09.455534-08:00 odin kernel: amdgpu 0000:0c:00.0: Ring vcn_unified_0 reset succeeded<br>2026-12-09T22:40:09.455821-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed |
STOPPED at 2 hstack h264_vaapi run 1: kernel fault line
