# Core dumps of the crashed doctors (read-only), 2026-12-10

| pid | when (PST) | what | Vulkan ICD loaded | main thread | encoder |
|---|---|---|---|---|---|
| 11224 | 12-09 20:17:27 | hw-test's doctor (04:17Z) | yes (radeon, lvp, dzn) | encode_one -> drop -> ff_vaapi_encode_close -> vaDestroyContext -> radeon_enc_destroy | av1_vaapi |
| 62572 | 12-09 20:59:43 | repro1 stage 2 it=2 | yes (radeon, lvp, dzn) | same | av1_vaapi |
| 70616 | 12-09 21:04:56 | repro2 stage 1 it=1, Vulkan hidden | no (only libvulkan.so.1, the loader) | same | av1_vaapi |
| 409019 | 11-29 23:05:13 | tier2_gui gui_decode_behind -> vaapi_hevc -> doctor encode | yes (radeon, lvp, dzn) | same (amdgpu_bo_destroy -> ac_drm_bo_va_op_raw) | av1_vaapi |

28095 (04:42Z): no core; the guard's SIGTERM/SIGKILL ended it first.

Aborting thread in all four: abort <- amdgpu_ctx_set_sw_reset_status <- amdgpu_cs_submit_ib<queue_type 1> <- util_queue_thread_func (radeonsi_drv_video.so's submit thread).
Codec found by reading the AVCodecContext's codec->name from the main thread's stack (gdb, core only).

Files: core-<pid>.txt (coredumpctl info), core-70616-bt.txt, core-62572-bt.txt (gdb thread apply all bt 30).
