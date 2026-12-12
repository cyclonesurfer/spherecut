# iso3

insv: target/hw-media/pair-hevc8-2880-2997-noisy-20s.insv (2 HEVC 2880x2880 29.97 fps). Stage D background: target/hw-media/hevc8-5k7-30fps-noisy-20s.mp4. Render node /dev/dri/renderD128.
kernel 7.3.4-200.fc44.x86_64, ffmpeg version 8.1.3, session 8, gnome-shell 65084

Stage C precheck: `ffmpeg -encoders | grep vulkan`: av1_vulkan h264_vulkan hevc_vulkan.
vulkaninfo GPU0 AMD Radeon RX 7600 (RADV NAVI33): VK_KHR_video_encode_h264 VK_KHR_video_encode_h265 (no RADV_PERFTEST needed)
Every command runs with `-hide_banner -nostats -v info` in place of `-v error` (ffmpeg 8.1 prints -benchmark's lines only at info level); full stderr per run is in iso3-run-details.log.

| stage | run | start (UTC) | exit | frames | wall s | fps | bench rtime/utime/maxrss | kernel lines |
|---|---|---|---|---|---|---|---|---|
| B1 | 1 | 08:18:42 | 0 | 600 | 25.2 | 23.8 | utime=284.180s maxrss=3920600KiB | none |
| B2 | 1 | 08:19:07 | 0 | 600 | 14.1 | 42.6 | utime=119.014s maxrss=3266028KiB | none |
| B3 | 1 | 08:19:21 | 0 | 150 | 9.1 | 16.5 | utime=62.884s maxrss=2536180KiB | none |
| B4 | 1 | 08:19:30 | 0 | 600 | 12.1 | 49.7 | utime=134.399s maxrss=1187080KiB | none |
| A h264_vaapi | 1 | 08:19:42 | 0 | 600 | 16.1 | 37.2 | utime=174.808s maxrss=1495464KiB | none |
| A h264_vaapi | 2 | 08:19:59 | 0 | 600 | 16.1 | 37.2 | utime=173.437s maxrss=1496152KiB | none |
| A h264_vaapi | 3 | 08:20:15 | 0 | 600 | 16.1 | 37.1 | utime=174.356s maxrss=1438656KiB | none |
| A h264_vaapi | 4 | 08:20:31 | 0 | 600 | 16.1 | 37.2 | utime=173.142s maxrss=1446772KiB | none |
| A h264_vaapi | 5 | 08:20:47 | 0 | 600 | 16.1 | 37.2 | utime=172.516s maxrss=1494256KiB | none |
| A hevc_vaapi | 1 | 08:21:03 | 137 | 0 | 9.0 | 0 | ? | 2026-12-10T00:21:06.441544-08:00 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State<br>2026-12-10T00:21:06.465944-08:00 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed<br>2026-12-10T00:21:06.466275-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created<br>2026-12-10T00:21:06.466519-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data<br>2026-12-10T00:21:06.466764-08:00 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=505134, emitted seq=505135<br>2026-12-10T00:21:06.466992-08:00 odin kernel: amdgpu 0000:0c:00.0:  Process ffmpeg pid 229413 thread ffmpeg:cs0 pid 229417<br>2026-12-10T00:21:06.467213-08:00 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset<br>2026-12-10T00:21:06.694020-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n<br>2026-12-10T00:21:06.943535-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x00000080 != 0x00000040n<br>2026-12-10T00:21:07.193531-08:00 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n<br>2026-12-10T00:21:07.194580-08:00 odin kernel: amdgpu 0000:0c:00.0: [mmhub] page fault (src_id:0 ring:40 vmid:14 pasid:3198)<br>2026-12-10T00:21:07.194823-08:00 odin kernel: amdgpu 0000:0c:00.0:  Process ffmpeg pid 229413 thread ffmpeg:cs0 pid 229417<br>2026-12-10T00:21:07.195048-08:00 odin kernel: amdgpu 0000:0c:00.0:   in page starting at address 0x0000000000fff000 from client 18<br>2026-12-10T00:21:07.195270-08:00 odin kernel: amdgpu 0000:0c:00.0: MMVM_L2_PROTECTION_FAULT_STATUS:0x00E42650<br>2026-12-10T00:21:07.195490-08:00 odin kernel: amdgpu 0000:0c:00.0:          Faulty UTCL2 client ID: VCNU0 (0x13)<br>2026-12-10T00:21:07.195766-08:00 odin kernel: amdgpu 0000:0c:00.0:          MORE_FAULTS: 0x0<br>2026-12-10T00:21:07.195994-08:00 odin kernel: amdgpu 0000:0c:00.0:          WALKER_ERROR: 0x0<br>2026-12-10T00:21:07.196211-08:00 odin kernel: amdgpu 0000:0c:00.0:          PERMISSION_FAULTS: 0x5<br>2026-12-10T00:21:07.196434-08:00 odin kernel: amdgpu 0000:0c:00.0:          MAPPING_ERROR: 0x0<br>2026-12-10T00:21:07.196661-08:00 odin kernel: amdgpu 0000:0c:00.0:          RW: 0x1 |
STOPPED at A hevc_vaapi run 1: full GPU reset or lost session
