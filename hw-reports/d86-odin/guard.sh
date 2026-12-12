#!/bin/bash
# D86 on odin: every 3 s, grep the kernel log the watcher writes for an amdgpu fault, timeout or
# reset. On the first match: note it, kill the run's process group (run.pgid) and exit.
cd /home/pat/spherecut || exit 1
L=target/d86-logs; K=$L/kernel.log; P=$L/progress.log
PAT='ring .* timeout|page fault|ring reset|reset failed|MODE1|gpu reset|wedged|vcn.*(hang|timeout)|guilty|REG_WAIT timeout|VM flush|PSP .*fail|ip_resume failed|resume of IP block'
while sleep 3; do
  if grep -qiE "$PAT" "$K"; then
    { echo "$(date -u +%FT%TZ) GUARD: kernel match:"; grep -iE "$PAT" "$K" | head -20; } >> "$P"
    pg=$(tr -d ' ' < $L/run.pgid 2>/dev/null)
    [ -n "$pg" ] && { echo "$(date -u +%FT%TZ) GUARD: killing process group $pg" >> "$P"; kill -TERM -- "-$pg"; sleep 3; kill -KILL -- "-$pg"; } 2>/dev/null
    echo "$(date -u +%FT%TZ) GUARD: done" >> "$P"; sync; exit 0
  fi
done
