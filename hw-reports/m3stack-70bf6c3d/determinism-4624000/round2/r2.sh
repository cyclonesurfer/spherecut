#!/bin/bash
# Round 2 at 4624000: 360 with RADV_DEBUG=nodcc, flat as is, 360 on lavapipe. Stops at the first kernel line.
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
B=$PWD/target/release/spherecut; O=/tmp/m3stack-h7; K=target/m3stack-logs/kernel-h.log; LOG=$O/r2-run.log; : > $LOG
PAT='ring .* timeout|page fault|ring reset|reset failed|MODE1|gpu reset|wedged|vcn.*(hang|timeout)|guilty'
run() { local n=$1; shift
  grep -Eqi "$PAT" $K && { echo "STOP before $n: kernel line" >> $LOG; exit 2; }
  local s=$(date +%s.%N); setsid /usr/bin/time -v -o $O/$n.time "$@" > $O/$n.json 2>$O/$n.err & local p=$!
  while kill -0 $p 2>/dev/null; do grep -Eqi "$PAT" $K && { sleep 3; kill -9 -$p; }; sleep 1; done
  wait $p; echo "$n exit=$? $(echo "$(date +%s.%N)-$s" | bc | xargs printf %.1f)s" >> $LOG; }
for i in 1 2 3; do run nodcc-$i env RADV_DEBUG=nodcc $B render $O/clip8-360.spherecut -o $O/nodcc-$i.mp4 --range 0..150f --json --overwrite; done
for i in 1 2 3; do run flat150-$i $B render $O/clip8-flat.spherecut -o $O/flat150-$i.mp4 --range 0..150f --json --overwrite; done
for i in 1 2; do run cpu-$i $B render $O/clip8-360.spherecut -o $O/cpu-$i.mp4 --range 0..150f --json --overwrite --adapter cpu; done
: > $O/r2-md5.txt
for f in $O/nodcc-*.mp4 $O/flat150-*.mp4 $O/cpu-*.mp4; do md5sum $f >> $O/r2-md5.txt; ffmpeg -v error -i $f -map 0:v -f framemd5 - > $f.framemd5; done
echo DONE >> $LOG
