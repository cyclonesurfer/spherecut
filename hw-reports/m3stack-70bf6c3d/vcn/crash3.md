# odin crash 3: 2026-12-10 04:42Z (20:42 PST)

- No reboot: boot 0 since 2026-12-09 20:22:36 PST.
- Running: group spherecut_motion (only test: spherecut_motion::stabilize::tests::free_continuity_margins, CPU only), started 04:40:58Z. Its log ends at '==> running Tier 2 tests'; no report was written.
- Faulting process: 'spherecut' pid 28095 (thread spherecut:cs0). hw-test runs target/release/spherecut doctor right after a group's tests (xtask/src/hw_test.rs:1677-1678), so the step was the post-test doctor, as at 04:17Z.
- Engine blamed: VCN, ring vcn_unified_0. The ring reset failed, then a full GPU MODE1 reset (VRAM lost) succeeded, then 'device wedged, but no recovery needed'. No gfx, sdma or page-fault lines.
- Guard: matched at 04:42:02Z, killed process group 12564 (our run), done 04:42:06Z.
- Desktop: gnome-shell pid 4443 'amdgpu: The CS has cancelled because the context is lost. This context is innocent.', SIGABRT at 20:42:04.7, core dumped; GDM greeter, Pat logged in again 20:42:15-20:42:25 (new gnome-shell 30674); localsearch-3 dumped core 20:42:52.
- Kernel: nothing between 20:41:31 and 20:42:01.7 PST.

## Kernel lines (amdgpu/drm/VCN/reset/wedged, boot 0 since 20:30 PST)
```
Dec 09 20:42:01.737553 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State
Dec 09 20:42:01.742546 odin kernel: amdgpu 0000:0c:00.0: Dumping IP State Completed
Dec 09 20:42:01.742838 odin kernel: amdgpu 0000:0c:00.0: [drm] AMDGPU device coredump file has been created
Dec 09 20:42:01.743107 odin kernel: amdgpu 0000:0c:00.0: [drm] Check your /sys/class/drm/card0/device/devcoredump/data
Dec 09 20:42:01.743389 odin kernel: amdgpu 0000:0c:00.0: ring vcn_unified_0 timeout, signaled seq=46200, emitted seq=46201
Dec 09 20:42:01.743679 odin kernel: amdgpu 0000:0c:00.0:  Process spherecut pid 28095 thread spherecut:cs0 pid 28096
Dec 09 20:42:01.743943 odin kernel: amdgpu 0000:0c:00.0: Starting vcn_unified_0 ring reset
Dec 09 20:42:01.989676 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:42:02.235531 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x000002c0 != 0x00000280n
Dec 09 20:42:02.481530 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:42:02.732602 odin kernel: amdgpu 0000:0c:00.0: Ring vcn_unified_0 reset failed
Dec 09 20:42:02.732968 odin kernel: amdgpu 0000:0c:00.0: GPU reset begin!. Source:  1
Dec 09 20:42:03.186535 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:42:03.433537 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_RB_RPTR] failed to reach value 0x00000040 != 0x00000000n
Dec 09 20:42:03.680531 odin kernel: amdgpu 0000:0c:00.0: Register(0) [regUVD_POWER_STATUS] failed to reach value 0x00000001 != 0x00000000n
Dec 09 20:42:03.762530 odin kernel: amdgpu 0000:0c:00.0: MODE1 reset
Dec 09 20:42:03.762825 odin kernel: amdgpu 0000:0c:00.0: GPU mode1 reset
Dec 09 20:42:03.763098 odin kernel: amdgpu 0000:0c:00.0: GPU smu mode1 reset
Dec 09 20:42:04.266538 odin kernel: amdgpu 0000:0c:00.0: GPU reset succeeded, trying to resume
Dec 09 20:42:04.266938 odin kernel: amdgpu 0000:0c:00.0: [drm] PCIE GART of 512M enabled (table at 0x0000008000900000).
Dec 09 20:42:04.267169 odin kernel: amdgpu 0000:0c:00.0: VRAM is lost due to GPU reset!
Dec 09 20:42:04.267388 odin kernel: amdgpu 0000:0c:00.0: PSP is resuming...
Dec 09 20:42:04.323528 odin kernel: amdgpu 0000:0c:00.0: reserve 0x1300000 from 0x81fc000000 for PSP TMR
Dec 09 20:42:04.420528 odin kernel: amdgpu 0000:0c:00.0: RAS: optional ras ta ucode is not available
Dec 09 20:42:04.428528 odin kernel: amdgpu 0000:0c:00.0: RAP: optional rap ta ucode is not available
Dec 09 20:42:04.428766 odin kernel: amdgpu 0000:0c:00.0: SECUREDISPLAY: optional securedisplay ta ucode is not available
Dec 09 20:42:04.428980 odin kernel: amdgpu 0000:0c:00.0: SMU is resuming...
Dec 09 20:42:04.472527 odin kernel: amdgpu 0000:0c:00.0: SMU is resumed successfully!
Dec 09 20:42:04.481529 odin kernel: amdgpu 0000:0c:00.0: [drm] DMUB hardware initialized: version=0x07003600
Dec 09 20:42:04.716000 odin kernel: amdgpu 0000:0c:00.0: GPU reset(1) succeeded!
Dec 09 20:42:04.729548 odin kernel: amdgpu 0000:0c:00.0: [drm] device wedged, but no recovery needed
```

## gnome-shell / coredump lines
```
Dec 09 20:42:04.717266 odin gnome-shell[4443]: amdgpu: The CS has cancelled because the context is lost. This context is innocent.
Dec 09 20:42:04.716000 odin audit[4443]: ANOM_ABEND auid=1000 uid=1000 gid=1000 ses=1 subj=unconfined_u:unconfined_r:unconfined_t:s0-s0:c0.c1023 pid=4443 comm="gnome-shel:cs0" exe="/usr/bin/gnome-shell" sig=6 res=1
Dec 09 20:42:04.729648 odin systemd-coredump[28140]: Process 4443 (gnome-shell) of user 1000 terminated abnormally with signal 6/ABRT, processing...
Dec 09 20:42:06.348840 odin systemd-coredump[28142]: Process 4443 (gnome-shell) of user 1000 dumped core.
Dec 09 20:42:06.509462 odin gnome-shell[12646]: (EE) failed to read Wayland events: Broken pipe
Dec 09 20:42:06.701501 odin gdm-password][3958]: pam_unix(gdm-password:session): session closed for user pat
Dec 09 20:42:07.285705 odin gnome-shell[28529]: Running GNOME Shell (using mutter 50.6) as a Wayland display server
Dec 09 20:42:07.348636 odin gnome-shell[28529]: Thread 'KMS thread' will be using high priority scheduling
Dec 09 20:42:07.366756 odin gnome-shell[28529]: Device '/dev/dri/card0' prefers shadow buffer
Dec 09 20:42:07.376197 odin gnome-shell[28529]: Added device '/dev/dri/card0' (amdgpu) using atomic mode setting.
Dec 09 20:42:07.380175 odin gnome-shell[28529]: Created gbm renderer for '/dev/dri/card0'
Dec 09 20:42:07.380184 odin gnome-shell[28529]: Boot VGA GPU /dev/dri/card0 selected as primary
Dec 09 20:42:07.382615 odin gnome-shell[28529]: Obtained a high priority EGL context
Dec 09 20:42:07.885935 odin gnome-shell[28529]: Using public X11 display :1024, (using unix:/tmp/.X11-unix/X1025 for managed services)
Dec 09 20:42:07.886004 odin gnome-shell[28529]: Using Wayland display name 'wayland-0'
Dec 09 20:42:07.891453 odin gnome-shell[28529]: Could not release device '/dev/input/event22' (13,86): GDBus.Error:org.freedesktop.login1.DeviceNotTaken: Device not taken
Dec 09 20:42:08.181766 odin gnome-shell[28529]: Unset XDG_SESSION_ID, getCurrentSessionProxy() called outside a user session. Asking logind directly.
Dec 09 20:42:08.256250 odin gnome-shell[28529]: Registering session with GDM
Dec 09 20:42:08.334489 odin gnome-shell[28529]: Unset XDG_SESSION_ID, getCurrentSessionProxy() called outside a user session. Asking logind directly.
Dec 09 20:42:08.487736 odin gnome-shell[28529]: Error looking up permission: GDBus.Error:org.freedesktop.portal.Error.NotFound: No entry for geolocation
Dec 09 20:42:08.488466 odin gnome-shell[28529]: Will monitor session c3
Dec 09 20:42:08.488640 odin gnome-shell[28529]: Will monitor session c3
Dec 09 20:42:08.920892 odin gnome-shell[28529]: Failed to record usage: GDBus.Error:org.freedesktop.MalcontentTimer1.Child.Error.IdentifyingUser: Error identifying user: Invalid or unknown user
Dec 09 20:42:08.930944 odin gnome-shell[28529]: Registering display with GDM
Dec 09 20:42:15.783348 odin gdm-password][30164]: pam_unix(gdm-password:auth): authentication failure; logname= uid=0 euid=0 tty=/dev/tty1 ruser= rhost=  user=pat
Dec 09 20:42:15.783387 odin gdm-password][30164]: gkr-pam: unable to locate daemon control file
Dec 09 20:42:15.783392 odin gdm-password][30164]: gkr-pam: stashed password to try later in open session
Dec 09 20:42:23.417773 odin gdm-password][30390]: gkr-pam: unable to locate daemon control file
Dec 09 20:42:23.417780 odin gdm-password][30390]: gkr-pam: stashed password to try later in open session
Dec 09 20:42:23.443010 odin gdm-password][30390]: pam_unix(gdm-password:session): session opened for user pat(uid=1000) by pat(uid=0)
Dec 09 20:42:23.450939 odin gdm-password][30390]: gkr-pam: gnome-keyring-daemon started properly and unlocked keyring
Dec 09 20:42:23.946907 odin gnome-shell[30674]: Running GNOME Shell (using mutter 50.6) as a Wayland display server
Dec 09 20:42:24.015904 odin gnome-shell[30674]: Thread 'KMS thread' will be using high priority scheduling
Dec 09 20:42:24.022314 odin gnome-shell[30674]: Device '/dev/dri/card0' prefers shadow buffer
Dec 09 20:42:24.031542 odin gnome-shell[30674]: Added device '/dev/dri/card0' (amdgpu) using atomic mode setting.
Dec 09 20:42:24.035447 odin gnome-shell[30674]: Created gbm renderer for '/dev/dri/card0'
Dec 09 20:42:24.035457 odin gnome-shell[30674]: Boot VGA GPU /dev/dri/card0 selected as primary
Dec 09 20:42:24.037936 odin gnome-shell[30674]: Obtained a high priority EGL context
Dec 09 20:42:24.511803 odin gnome-shell[30674]: Using public X11 display :0, (using unix:/tmp/.X11-unix/X1 for managed services)
Dec 09 20:42:24.511872 odin gnome-shell[30674]: Using Wayland display name 'wayland-0'
Dec 09 20:42:24.819055 odin gnome-shell[30674]: Unset XDG_SESSION_ID, getCurrentSessionProxy() called outside a user session. Asking logind directly.
Dec 09 20:42:24.943075 odin gnome-shell[30674]: Registering session with GDM
Dec 09 20:42:25.483320 odin gnome-shell[30674]: Error looking up permission: GDBus.Error:org.freedesktop.portal.Error.NotFound: No entry for geolocation
Dec 09 20:42:25.490564 odin gnome-shell[30674]: Will monitor session 6
Dec 09 20:42:25.577098 odin gnome-shell[28529]: Gio.IOErrorEnum: GDBus.Error:org.freedesktop.MalcontentTimer1.Child.Error.IdentifyingUser: Error identifying user: Invalid or unknown user
Dec 09 20:42:25.630563 odin gnome-shell[30674]: Failed to create colord color profile icc-462f84a668354460614aa68a73aceda5: Failed to map fd: mmap() failed: Permission denied
Dec 09 20:42:25.630587 odin gnome-shell[30674]: Failed to create colord color profile icc-36aca2482e24182f5ec05acca3eb9b4d: Failed to map fd: mmap() failed: Permission denied
Dec 09 20:42:25.711783 odin gnome-shell[30674]: Failed to create color profile from colord profile: Error opening file /run/gdm/home/gdm-greeter/.local/share/icc/edid-bf585560b641353668ad65a791dc2000.icc: Permission denied
Dec 09 20:42:25.711795 odin gnome-shell[30674]: Failed to create color profile from colord profile: Error opening file /run/gdm/home/gdm-greeter/.local/share/icc/edid-68db49fbb502f94def66ecbd2c482815.icc: Permission denied
Dec 09 20:42:26.926900 odin gnome-shell[30674]: GNOME Shell started at Wed Dec 09 2026 20:42:24 GMT-0800 (Pacific Standard Time)
Dec 09 20:42:26.927272 odin gnome-shell[30674]: Registering display with GDM
Dec 09 20:42:27.009072 odin gnome-shell[28529]: Shutting down GNOME Shell
Dec 09 20:42:29.720975 odin abrt-notification[33128]: Process 4475 (gnome-shell) crashed in ??()
Dec 09 20:42:37.737657 odin gnome-shell[30674]: Received error from D-Bus search provider org.gnome.Boxes.desktop: Gio.IOErrorEnum: Cannot invoke method; proxy is for the well-known name org.gnome.Boxes.SearchProvider without an owner, and proxy was constructed with the G_DBUS_PROXY_FLAGS_DO_NOT_AUTO_START flag
Dec 09 20:42:37.938355 odin gnome-shell[30674]: Received error from D-Bus search provider org.gnome.Boxes.desktop: Gio.IOErrorEnum: Cannot invoke method; proxy is for the well-known name org.gnome.Boxes.SearchProvider without an owner, and proxy was constructed with the G_DBUS_PROXY_FLAGS_DO_NOT_AUTO_START flag
Dec 09 20:42:51.832000 odin audit[4882]: ANOM_ABEND auid=1000 uid=1000 gid=1000 ses=1 subj=unconfined_u:unconfined_r:unconfined_t:s0-s0:c0.c1023 pid=4882 comm="localsearch-3" exe="/usr/libexec/localsearch-3" sig=6 res=1
Dec 09 20:42:51.836808 odin systemd-coredump[34007]: Process 4882 (localsearch-3) of user 1000 terminated abnormally with signal 6/ABRT, processing...
Dec 09 20:42:52.773744 odin systemd-coredump[34008]: Process 4882 (localsearch-3) of user 1000 dumped core.
Dec 09 20:42:58.095148 odin abrt-notification[34107]: Process 4917 (localsearch-3) crashed in __syscall_cancel_arch()
```

## Leftovers
Only our kernel watcher (journalctl -k -f, pid 12560) was left; killed. No hw-test, cargo or test binary was running.
