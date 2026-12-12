#!/bin/bash
# Round 3 at 4624000: x264 alone (cap, cap and one thread, no cap), then the export pinned to one CPU.
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
B=$PWD/target/release/spherecut; O=/tmp/m3stack-h7; K=target/m3stack-logs/kernel-r3.log; LOG=$O/r3-run.log; : > $LOG
PAT='ring .* timeout|page fault|ring reset|reset failed|MODE1|gpu reset|wedged|vcn.*(hang|timeout)|guilty'
run() { local n=$1; shift
  grep -Eqi "$PAT" $K && { echo "STOP before $n: kernel line" >> $LOG; exit 2; }
  local s=$(date +%s.%N); setsid /usr/bin/time -v -o $O/$n.time "$@" > $O/$n.json 2>$O/$n.err & local p=$!
  while kill -0 $p 2>/dev/null; do grep -Eqi "$PAT" $K && { sleep 3; kill -9 -$p; }; sleep 1; done
  wait $p; echo "$n exit=$? $(echo "$(date +%s.%N)-$s" | bc | xargs printf %.1f)s" >> $LOG; }
X="-nostdin -v error -y -i $O/nodcc-1.mp4 -an -c:v libx264 -preset medium -crf 18 -g 29 -x264-params open-gop=0 -pix_fmt yuv420p"
CAP="-maxrate 67500000 -bufsize 135000000"
for i in 1 2 3; do run x-cap-$i ffmpeg $X $CAP $O/x-cap-$i.mp4; done
for i in 1 2; do run x-cap1t-$i ffmpeg $X $CAP -threads 1 $O/x-cap1t-$i.mp4; done
for i in 1 2; do run x-nocap-$i ffmpeg $X $O/x-nocap-$i.mp4; done
for i in 1 2 3; do run one-$i taskset -c 0 $B render $O/clip8-360.spherecut -o $O/one-$i.mp4 --range 0..150f --json --overwrite; done
: > $O/r3-md5.txt
for f in $O/x-cap-*.mp4 $O/x-cap1t-*.mp4 $O/x-nocap-*.mp4 $O/one-*.mp4; do md5sum $f >> $O/r3-md5.txt; done
for f in $O/one-*.mp4; do ffmpeg -v error -i $f -map 0:v -f framemd5 - > $f.framemd5; done
echo DONE >> $LOG
