# repro1: odin VCN hang reproduced, 2026-12-10

Boot since 2026-12-09 20:22:36 PST; this boot already had a MODE1 reset at 04:42Z. Pat started repro1.sh at 04:52:49Z.

## Result
- Stage 1 (plain FFmpeg doing doctor's checks): 40 iterations, 480 commands, all exit 0, no kernel line. 04:52:51Z to 04:59:36Z.
- Stage 2 (spherecut doctor, 2 s gaps): it=1 pid 62544 exit 0 (0.27 s); it=2 pid 62572 started 04:59:39.436Z, hung VCN; exit 134 (SIGABRT, core dumped) after 5.17 s. stderr: 'amdgpu: The CS has cancelled because the context is lost. This context is guilty of a hard recovery.'
- Kernel's Process line: 'Process spherecut pid 62572 thread spherecut:cs0 pid 62575' = stage 2 it=2's PID.
- VCN ring reset failed -> full MODE1 reset (GPU reset(2) of this boot), VRAM lost. Then a gfx ring timeout blamed on firefox pid 32428 at 20:59:47.6, whose gfx ring reset succeeded.
- Desktop dropped: gnome-shell 30674 'context is lost. This context is innocent.', SIGABRT 20:59:53.3; session closed 20:59:55.1; GDM's shell started; Pat logged in again (new session 8, gnome-shell 65084).
- Stage 3 did not run. The script stopped at the HANG check (04:59:49.2Z) and stopped its watcher.

## Progress log (end)
```
2026-12-09T20:59:42.629828-08:00 odin kernel: amdgpu 0000:0c:00.0: GPU reset begin!. Source:  1
2026-12-09T20:59:44.153559-08:00 odin kernel: amdgpu 0000:0c:00.0: GPU reset succeeded, trying to resume
2026-12-09T20:59:44.154299-08:00 odin kernel: amdgpu 0000:0c:00.0: VRAM is lost due to GPU reset!
2026-12-09T20:59:44.602964-08:00 odin kernel: amdgpu 0000:0c:00.0: GPU reset(2) succeeded!
2026-12-09T20:59:44.616533-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
2026-12-09T20:59:47.596400-08:00 odin kernel: amdgpu 0000:0c:00.0: ring gfx_0.0.0 timeout, signaled seq=66602, emitted seq=66603
2026-12-09T20:59:47.596628-08:00 odin kernel: amdgpu 0000:0c:00.0:  Process firefox pid 32428 thread firefox:cs0 pid 32772
2026-12-09T20:59:47.597262-08:00 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
```

## Kernel lines, 30 s before the first error to the end (kernel-repro1.log + journal after the watcher stopped)
```
Dec 09 20:59:41.641561 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State
Dec 09 20:59:41.666005 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed
Dec 09 20:59:41.666289 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created
Dec 09 20:59:41.666553 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data
Dec 09 20:59:41.666772 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=48156, emitted seq=48157
Dec 09 20:59:41.666995 odin kernel: amdgpu 0000:0c:00.0:  Process spherecut pid 62572 thread spherecut:cs0 pid 62575
Dec 09 20:59:41.667207 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset
Dec 09 20:59:41.890544 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:59:42.135543 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x000002c0 != 0x00000280n
Dec 09 20:59:42.381543 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:59:42.629542 odin kernel: amdgpu 0000:0c:00.0: Ring vcn_unified_0 reset failed
Dec 09 20:59:42.629828 odin kernel: amdgpu 0000:0c:00.0: GPU reset begin!. Source:  1
Dec 09 20:59:43.080905 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:59:43.324529 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x00000040 != 0x00000000n
Dec 09 20:59:43.569596 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:59:43.648548 odin kernel: amdgpu 0000:0c:00.0: MODE1 reset
Dec 09 20:59:43.649006 odin kernel: amdgpu 0000:0c:00.0: GPU mode1 reset
Dec 09 20:59:43.649284 odin kernel: amdgpu 0000:0c:00.0: GPU smu mode1 reset
Dec 09 20:59:44.153559 odin kernel: amdgpu 0000:0c:00.0: GPU reset succeeded, trying to resume
Dec 09 20:59:44.154030 odin kernel: amdgpu 0000:0c:00.0: [drm] PCIE GART of 512M enabled (table at 0x0000008000900000).
Dec 09 20:59:44.154299 odin kernel: amdgpu 0000:0c:00.0: VRAM is lost due to GPU reset!
Dec 09 20:59:44.154514 odin kernel: amdgpu 0000:0c:00.0: PSP is resuming...
Dec 09 20:59:44.210534 odin kernel: amdgpu 0000:0c:00.0: reserve 0x1300000 from 0x81fc000000 for PSP TMR
Dec 09 20:59:44.308528 odin kernel: amdgpu 0000:0c:00.0: RAS: optional ras ta ucode is not available
Dec 09 20:59:44.315532 odin kernel: amdgpu 0000:0c:00.0: RAP: optional rap ta ucode is not available
Dec 09 20:59:44.315868 odin kernel: amdgpu 0000:0c:00.0: SECUREDISPLAY: optional securedisplay ta ucode is not available
Dec 09 20:59:44.316133 odin kernel: amdgpu 0000:0c:00.0: SMU is resuming...
Dec 09 20:59:44.361058 odin kernel: amdgpu 0000:0c:00.0: SMU is resumed successfully!
Dec 09 20:59:44.369545 odin kernel: amdgpu 0000:0c:00.0: [drm] DMUB hardware initialized: version=0x07003600
Dec 09 20:59:44.602964 odin kernel: amdgpu 0000:0c:00.0: GPU reset(2) succeeded!
Dec 09 20:59:44.616533 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
Dec 09 20:59:47.593584 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State
Dec 09 20:59:47.595538 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed
Dec 09 20:59:47.595964 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created
Dec 09 20:59:47.596184 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data
Dec 09 20:59:47.596400 odin kernel: amdgpu 0000:0c:00.0: ring gfx_0.0.0 timeout, signaled seq=66602, emitted seq=66603
Dec 09 20:59:47.596628 odin kernel: amdgpu 0000:0c:00.0:  Process firefox pid 32428 thread firefox:cs0 pid 32772
Dec 09 20:59:47.596841 odin kernel: amdgpu 0000:0c:00.0: Starting gfx_0.0.0 ring reset
Dec 09 20:59:47.597052 odin kernel: amdgpu 0000:0c:00.0: Ring gfx_0.0.0 reset succeeded
Dec 09 20:59:47.597262 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
Dec 09 20:59:55.004929 odin kernel: rfkill: input handler enabled
Dec 09 20:59:56.882581 odin kernel: rfkill: input handler disabled
Dec 09 21:00:03.122539 odin kernel: rfkill: input handler enabled
Dec 09 21:00:04.552013 odin kernel: rfkill: input handler disabled
```

## Desktop and coredump lines
```
Dec 09 20:59:42.629000 odin audit[62572]: ANOM_ABEND auid=1000 uid=1000 gid=1000 ses=1 subj=unconfined_u:unconfined_r:unconfined_t:s0-s0:c0.c1023 pid=62572 comm="spherecut:cs0" exe="/home/pat/spherecut/target/release/spherecut" sig=6 res=1
Dec 09 20:59:42.633350 odin systemd-coredump[62584]: Process 62572 (spherecut) of user 1000 terminated abnormally with signal 6/ABRT, processing...
Dec 09 20:59:43.250231 odin systemd-coredump[62585]: Process 62572 (spherecut) of user 1000 dumped core.
Dec 09 20:59:53.316000 odin audit[30674]: ANOM_ABEND auid=1000 uid=1000 gid=1000 ses=1 subj=unconfined_u:unconfined_r:unconfined_t:s0-s0:c0.c1023 pid=30674 comm="gnome-shel:cs0" exe="/usr/bin/gnome-shell" sig=6 res=1
Dec 09 20:59:53.317467 odin gnome-shell[30674]: amdgpu: The CS has cancelled because the context is lost. This context is innocent.
Dec 09 20:59:53.320676 odin systemd-coredump[62636]: Process 30674 (gnome-shell) of user 1000 terminated abnormally with signal 6/ABRT, processing...
Dec 09 20:59:54.779979 odin systemd-coredump[62637]: Process 30674 (gnome-shell) of user 1000 dumped core.
Dec 09 20:59:55.106010 odin gdm-password][30390]: pam_unix(gdm-password:session): session closed for user pat
Dec 09 20:59:55.722447 odin gnome-shell[63007]: Running GNOME Shell (using mutter 50.6) as a Wayland display server
Dec 09 20:59:55.784369 odin gnome-shell[63007]: Thread 'KMS thread' will be using high priority scheduling
Dec 09 20:59:55.800196 odin gnome-shell[63007]: Device '/dev/dri/card0' prefers shadow buffer
Dec 09 20:59:55.809394 odin gnome-shell[63007]: Added device '/dev/dri/card0' (amdgpu) using atomic mode setting.
```
