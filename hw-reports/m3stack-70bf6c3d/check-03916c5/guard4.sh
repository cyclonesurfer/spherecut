#!/bin/bash
# Every 3 s: grep kernel-d.log for any amdgpu fault/timeout/reset. On the first match,
# note it, kill the master run's process group (run.pgid) and exit.
cd /home/pat/spherecut || exit 1
L=target/m3stack-logs; K=$L/kernel-d.log; P=$L/progress.log
PAT='ring .* timeout|page fault|ring reset|reset failed|MODE1|gpu reset|wedged|vcn.*(hang|timeout)|guilty'
while sleep 3; do
  if grep -qiE "$PAT" "$K"; then
    { echo "$(date -u +%FT%TZ) GUARD4: kernel match:"; grep -iE "$PAT" "$K" | head -20; } >> "$P"
    pg=$(tr -d ' ' < $L/run.pgid)
    [ -n "$pg" ] && { echo "$(date -u +%FT%TZ) GUARD4: killing process group $pg" >> "$P"; kill -TERM -- "-$pg"; sleep 3; kill -KILL -- "-$pg"; } 2>/dev/null
    echo "$(date -u +%FT%TZ) GUARD4: done" >> "$P"; sync; exit 0
  fi
done
