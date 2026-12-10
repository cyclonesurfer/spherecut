# odin: VCN hang isolation, 2026-12-10 (measure only)

## Boot check
Boot 0 started 2026-12-09 20:22:36 PST (04:22:36Z), after a clean shutdown at 20:22:10 PST. Kernel 7.3.4-200.fc44. No VCN timeout, wedged or GPU reset line in boot 0 before or during the test.

## Versions
```
7.3.4-200.fc44.x86_64
mesa-va-drivers-freeworld-26.2.7-1.fc44.x86_64
mesa-vulkan-drivers-freeworld-26.2.7-1.fc44.x86_64
mesa-vulkan-drivers-freeworld-26.2.7-1.fc44.i686
libva-2.23.0-3.fc44.x86_64
libva-2.23.0-3.fc44.i686
ffmpeg-8.1.3-2.fc44.x86_64
ffmpeg-libs-8.1.3-2.fc44.x86_64
linux-firmware-20261019-1.fc44.noarch
amd-gpu-firmware-20261019-1.fc44.noarch
vcn_fw_version 0x09118037  (kernel: ENC 1.24 DEC 9 VEP 0 Revision 55)
devcoredump: none (the 20:17 dump did not survive the reboot)
```

## Previous boot (e1a6daa6), amdgpu/drm/VCN lines from 20:16:55 PST to its end
```
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=49, emitted seq=50
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0:  Process spherecut pid 11224 thread spherecut:cs0 pid 11227
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset
Dec 09 20:17:25 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:17:26 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x000002c0 != 0x00000280n
Dec 09 20:17:26 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:17:26 odin kernel: amdgpu 0000:0c:00.0: Ring vcn_unified_0 reset succeeded
Dec 09 20:17:26 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
```
That boot then shut down cleanly at 20:22:10 PST. Full log: kernel-boot-1.log.

## Commands (D=/dev/dri/renderD128, timeout 120 each, 3 s settle + sync + kernel check after each)
```
04:24:48 === vcn_iso.sh start
04:24:48 START r1 vaapi-decode h264-high.h264: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/h264-high.h264 -f null -
04:24:51 END r1 vaapi-decode h264-high.h264 exit=0 wall=.147221171s
04:24:51 START r1 vulkan-decode h264-high.h264: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/h264-high.h264 -f null -
04:24:54 END r1 vulkan-decode h264-high.h264 exit=0 wall=.191635501s
04:24:54 START r1 vaapi-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main.hevc -f null -
04:24:57 END r1 vaapi-decode hevc-main.hevc exit=0 wall=.144352901s
04:24:57 START r1 vulkan-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main.hevc -f null -
04:25:00 END r1 vulkan-decode hevc-main.hevc exit=0 wall=.185506652s
04:25:00 START r1 vaapi-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main10.hevc -f null -
04:25:04 END r1 vaapi-decode hevc-main10.hevc exit=0 wall=.146535734s
04:25:04 START r1 vulkan-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main10.hevc -f null -
04:25:07 END r1 vulkan-decode hevc-main10.hevc exit=0 wall=.183428428s
04:25:07 START r1 vaapi-decode av1-main.obu: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/av1-main.obu -f null -
04:25:10 END r1 vaapi-decode av1-main.obu exit=0 wall=.148973794s
04:25:10 START r1 vulkan-decode av1-main.obu: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/av1-main.obu -f null -
04:25:13 END r1 vulkan-decode av1-main.obu exit=0 wall=.176079472s
04:25:13 START r1 h264_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v h264_vaapi -f null -
04:25:16 END r1 h264_vaapi exit=0 wall=.173118915s
04:25:16 START r1 hevc_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v hevc_vaapi -f null -
04:25:20 END r1 hevc_vaapi exit=0 wall=.175304153s
04:25:20 START r1 hevc_vaapi main10: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=p010,hwupload -c:v hevc_vaapi -profile:v main10 -f null -
04:25:23 END r1 hevc_vaapi main10 exit=0 wall=.174932734s
04:25:23 START r1 av1_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v av1_vaapi -f null -
04:25:26 END r1 av1_vaapi exit=0 wall=.179854487s
04:25:26 START r2 vaapi-decode h264-high.h264: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/h264-high.h264 -f null -
04:25:29 END r2 vaapi-decode h264-high.h264 exit=0 wall=.144061069s
04:25:29 START r2 vulkan-decode h264-high.h264: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/h264-high.h264 -f null -
04:25:33 END r2 vulkan-decode h264-high.h264 exit=0 wall=.186052863s
04:25:33 START r2 vaapi-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main.hevc -f null -
04:25:36 END r2 vaapi-decode hevc-main.hevc exit=0 wall=.161053657s
04:25:36 START r2 vulkan-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main.hevc -f null -
04:25:39 END r2 vulkan-decode hevc-main.hevc exit=0 wall=.195506983s
04:25:39 START r2 vaapi-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main10.hevc -f null -
04:25:42 END r2 vaapi-decode hevc-main10.hevc exit=0 wall=.152824808s
04:25:42 START r2 vulkan-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main10.hevc -f null -
04:25:46 END r2 vulkan-decode hevc-main10.hevc exit=0 wall=.216517728s
04:25:46 START r2 vaapi-decode av1-main.obu: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/av1-main.obu -f null -
04:25:50 END r2 vaapi-decode av1-main.obu exit=0 wall=.159072026s
04:25:50 START r2 vulkan-decode av1-main.obu: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/av1-main.obu -f null -
04:25:53 END r2 vulkan-decode av1-main.obu exit=0 wall=.176048194s
04:25:53 START r2 h264_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v h264_vaapi -f null -
04:25:56 END r2 h264_vaapi exit=0 wall=.174610560s
04:25:56 START r2 hevc_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v hevc_vaapi -f null -
04:25:59 END r2 hevc_vaapi exit=0 wall=.187089163s
04:25:59 START r2 hevc_vaapi main10: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=p010,hwupload -c:v hevc_vaapi -profile:v main10 -f null -
04:26:02 END r2 hevc_vaapi main10 exit=0 wall=.178285360s
04:26:02 START r2 av1_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v av1_vaapi -f null -
04:26:06 END r2 av1_vaapi exit=0 wall=.176974840s
04:26:06 START r3 vaapi-decode h264-high.h264: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/h264-high.h264 -f null -
04:26:09 END r3 vaapi-decode h264-high.h264 exit=0 wall=.151125800s
04:26:09 START r3 vulkan-decode h264-high.h264: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/h264-high.h264 -f null -
04:26:12 END r3 vulkan-decode h264-high.h264 exit=0 wall=.191208537s
04:26:12 START r3 vaapi-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main.hevc -f null -
04:26:15 END r3 vaapi-decode hevc-main.hevc exit=0 wall=.146858713s
04:26:15 START r3 vulkan-decode hevc-main.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main.hevc -f null -
04:26:19 END r3 vulkan-decode hevc-main.hevc exit=0 wall=.188384914s
04:26:19 START r3 vaapi-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/hevc-main10.hevc -f null -
04:26:22 END r3 vaapi-decode hevc-main10.hevc exit=0 wall=.149640698s
04:26:22 START r3 vulkan-decode hevc-main10.hevc: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/hevc-main10.hevc -f null -
04:26:25 END r3 vulkan-decode hevc-main10.hevc exit=0 wall=.180421017s
04:26:25 START r3 vaapi-decode av1-main.obu: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i crates/media/fixtures/av1-main.obu -f null -
04:26:28 END r3 vaapi-decode av1-main.obu exit=0 wall=.156961219s
04:26:28 START r3 vulkan-decode av1-main.obu: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i crates/media/fixtures/av1-main.obu -f null -
04:26:32 END r3 vulkan-decode av1-main.obu exit=0 wall=.191213632s
04:26:32 START r3 h264_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v h264_vaapi -f null -
04:26:35 END r3 h264_vaapi exit=0 wall=.180741408s
04:26:35 START r3 hevc_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v hevc_vaapi -f null -
04:26:38 END r3 hevc_vaapi exit=0 wall=.175768178s
04:26:38 START r3 hevc_vaapi main10: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=p010,hwupload -c:v hevc_vaapi -profile:v main10 -f null -
04:26:41 END r3 hevc_vaapi main10 exit=0 wall=.174119957s
04:26:41 START r3 av1_vaapi: ffmpeg -hide_banner -v warning -vaapi_device /dev/dri/renderD128 -f lavfi -i testsrc2=size=256x256:rate=30 -frames:v 30 -vf format=nv12,hwupload -c:v av1_vaapi -f null -
04:26:45 END r3 av1_vaapi exit=0 wall=.180683259s
04:26:45 START doctor 1: target/release/spherecut doctor
04:26:48 END doctor 1 exit=0 wall=.297754369s
04:26:48 START doctor 2: target/release/spherecut doctor
04:26:51 END doctor 2 exit=0 wall=.275427447s
04:26:51 START doctor 3: target/release/spherecut doctor
04:26:55 END doctor 3 exit=0 wall=.279737512s
04:26:55 START clip004 vaapi 1: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i samples/insta360-x5/VID_20261022_165451_00_004.insv -map 0:v:0 -frames:v 300 -f null -
04:27:00 END clip004 vaapi 1 exit=0 wall=2.288540648s
04:27:00 START clip004 vaapi 2: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i samples/insta360-x5/VID_20261022_165451_00_004.insv -map 0:v:0 -frames:v 300 -f null -
04:27:05 END clip004 vaapi 2 exit=0 wall=2.205962813s
04:27:05 START clip004 vaapi 3: ffmpeg -hide_banner -v warning -hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -i samples/insta360-x5/VID_20261022_165451_00_004.insv -map 0:v:0 -frames:v 300 -f null -
04:27:10 END clip004 vaapi 3 exit=0 wall=2.199192572s
04:27:10 START clip004 vulkan: ffmpeg -hide_banner -v warning -init_hw_device vulkan=vk -hwaccel vulkan -hwaccel_device vk -i samples/insta360-x5/VID_20261022_165451_00_004.insv -map 0:v:0 -frames:v 300 -f null -
04:27:15 END clip004 vulkan exit=0 wall=1.312413900s
04:27:15 === vcn_iso.sh done, clean
```

Kernel lines from the watcher (kernel-iso.log) during the test: none matching amdgpu, drm or VCN.

FFmpeg's only output (iso-ffmpeg.log): the VA-API encoders' 'No quality level set; using default' notes.

## Result
Clean: 43 commands, all exit 0, no kernel line. Three rounds of plain FFmpeg (VA-API and Vulkan decode of the 4 doctor fixtures, 4 VA-API encodes), spherecut doctor x3 (every decode and encode cell 'works'), clip 004 VA-API decode of 300 frames x3 (about 2.2 s each) and Vulkan x1 (1.3 s). Stopped at: the end.
