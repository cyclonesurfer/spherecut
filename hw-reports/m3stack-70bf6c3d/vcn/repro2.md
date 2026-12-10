# repro2: odin, 2026-12-10 05:04Z

Boot since 2026-12-09 20:22:36 PST, with MODE1 resets at 04:42Z and 04:59Z. Pat started repro2.sh at 05:04:53Z.

## Result
- HANG on stage 1, it=1: `env VK_DRIVER_FILES=/nonexistent.json VK_ICD_FILENAMES=/nonexistent.json target/release/spherecut doctor`, pid 70616, started 05:04:53.195Z; exit 134 (SIGABRT, core dumped) after 3.44 s.
- Kernel: 'Process spherecut pid 70616 thread spherecut:cs0 pid 70619' (same PID).
- Clean before it: none (0 of 40 in stage 1). Stages 2 and 3 did not run.
- VCN ring reset SUCCEEDED; no MODE1, no GPU reset, no page fault.
- Desktop did not drop: no gnome-shell abort; session 8 still active.
- stderr: 'amdgpu: The CS has cancelled because the context is lost. This context is guilty of a hard recovery.'
- Mask NOT verified: doctor aborted before printing, repro2-doctor-1.txt is empty, so the mask check never ran and there are no Vulkan rows to show. doctor opens VA-API before Vulkan (crates/media/src/doctor.rs:629-630).

## Progress log
```
05:04:53.172 === repro2.sh start; boot since 2026-12-09 20:22:36 (this boot had MODE1 resets at 04:42Z and 04:59Z); watcher pid 70607
05:04:53.195 START stage=1 it=1 pid=70616 cmd: env VK_DRIVER_FILES=/nonexistent.json VK_ICD_FILENAMES=/nonexistent.json target/release/spherecut doctor
05:04:56.634 END   stage=1 it=1 pid=70616 exit=134 wall=3.439350436s
05:05:01.165 HANG after stage=1 it=1 pid=70616 cmd: env VK_DRIVER_FILES=/nonexistent.json VK_ICD_FILENAMES=/nonexistent.json target/release/spherecut doctor
2026-12-09T21:04:55.373372-08:00 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=48191, emitted seq=48192
2026-12-09T21:04:55.373662-08:00 odin kernel: amdgpu 0000:0c:00.0:  Process spherecut pid 70616 thread spherecut:cs0 pid 70619
2026-12-09T21:04:56.112815-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
```

## Kernel lines (none in the 30 s before 21:04:55.37 PST)
```
Dec 09 21:04:55.369777 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State
Dec 09 21:04:55.372542 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed
Dec 09 21:04:55.372847 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created
Dec 09 21:04:55.373111 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data
Dec 09 21:04:55.373372 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=48191, emitted seq=48192
Dec 09 21:04:55.373662 odin kernel: amdgpu 0000:0c:00.0:  Process spherecut pid 70616 thread spherecut:cs0 pid 70619
Dec 09 21:04:55.373881 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset
Dec 09 21:04:55.618547 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 21:04:55.864545 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x000000c0 != 0x00000080n
Dec 09 21:04:56.110539 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 21:04:56.112558 odin kernel: amdgpu 0000:0c:00.0: Ring vcn_unified_0 reset succeeded
Dec 09 21:04:56.112815 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
```

## Other
```
Dec 09 21:04:56.110000 odin audit[70616]: ANOM_ABEND auid=1000 uid=1000 gid=1000 ses=1 subj=unconfined_u:unconfined_r:unconfined_t:s0-s0:c0.c1023 pid=70616 comm="spherecut:cs0" exe="/home/pat/spherecut/target/release/spherecut" sig=6 res=1
Dec 09 21:04:56.115405 odin systemd-coredump[70626]: Process 70616 (spherecut) of user 1000 terminated abnormally with signal 6/ABRT, processing...
Dec 09 21:04:56.601031 odin systemd-coredump[70628]: Process 70616 (spherecut) of user 1000 dumped core.
```
