#!/bin/bash
# iso2: isolate the export's VCN page fault. Stops at the first amdgpu fault line.
cd /home/pat/spherecut
L=target/m3stack-logs; OUT=$L/iso2-out; MD=$L/iso2.md; K=$L/kernel-iso2.log
INSV=target/hw-media/pair-hevc8-2880-2997-noisy-20s.insv
CLIP=target/hw-media/hevc8-5k7-30fps-noisy-20s.mp4
DEV=/dev/dri/renderD128
PAT='page fault|ring .* timeout|wedged|gpu reset|reset|vcn.*(hang|timeout)|MODE1|guilty'
mkdir -p $OUT; : > $K
journalctl -k -f -n 0 -o short-iso-precise --no-pager >> $K 2>&1 &
JP=$!; trap 'kill $JP 2>/dev/null' EXIT
sleep 1
{ echo "# iso2"; echo; echo "insv: $INSV"; echo "5.7K clip: $CLIP"; echo "render node: $DEV"; echo "kernel $(uname -r), $(ffmpeg -version | head -1)"; echo;
  echo "| stage | run | start (UTC) | exit | wall s | kernel lines |"; echo "|---|---|---|---|---|---|"; } > $MD
run() { # stage run cmd...
  local st=$1 n=$2; shift 2
  local before=$(wc -l < $K) t0=$(date +%s.%N) start=$(date -u +%H:%M:%S)
  setsid "$@" > $OUT/stderr.txt 2>&1 & local p=$!
  while kill -0 $p 2>/dev/null; do
    if tail -n +$((before+1)) $K | grep -Eqi "$PAT"; then sleep 3; kill -9 -$p 2>/dev/null; fi
    sleep 1
  done
  wait $p; local rc=$?
  sleep 2
  local w=$(echo "$(date +%s.%N) - $t0" | bc | xargs printf %.1f)
  local kl=$(tail -n +$((before+1)) $K | grep -i amdgpu | sed 's/|/\\|/g' | head -20 | paste -sd'<' | sed 's/</<br>/g')
  echo "| $st | $n | $start | $rc | $w | ${kl:-none} |" >> $MD
  [ -s $OUT/stderr.txt ] && { echo "  stderr: $(head -c 300 $OUT/stderr.txt | tr '\n' ' ')"; } >> $L/iso2-stderr.log
  rm -f $OUT/*.mp4
  if tail -n +$((before+1)) $K | grep -Eqi "$PAT"; then echo; echo "STOPPED at $st run $n: kernel fault line" >> $MD; exit 2; fi
}
for i in 1 2 3; do run "1 decode both lenses" $i ffmpeg -v error -hwaccel vaapi -hwaccel_device $DEV -i $INSV -map 0:v:0 -map 0:v:1 -t 20 -f null -; done
FC="[0:v:0][0:v:1]hstack=inputs=2,scale=3840:1920,format=nv12,hwupload[v]"
for i in 1 2 3 4 5; do run "2 hstack h264_vaapi" $i ffmpeg -v error -init_hw_device vaapi=va:$DEV -filter_hw_device va -hwaccel vaapi -hwaccel_device va -i $INSV -filter_complex "$FC" -map "[v]" -c:v h264_vaapi -t 20 -y $OUT/s2h264-$i.mp4; done
for i in 1 2 3; do run "2 hstack hevc_vaapi" $i ffmpeg -v error -init_hw_device vaapi=va:$DEV -filter_hw_device va -hwaccel vaapi -hwaccel_device va -i $INSV -filter_complex "$FC" -map "[v]" -c:v hevc_vaapi -t 20 -y $OUT/s2hevc-$i.mp4; done
for i in 1 2 3; do run "3 5.7K scale_vaapi hevc_vaapi" $i ffmpeg -v error -hwaccel vaapi -hwaccel_device $DEV -hwaccel_output_format vaapi -i $CLIP -vf scale_vaapi=w=3840:h=1920 -c:v hevc_vaapi -t 20 -y $OUT/s3hevc-$i.mp4; done
for i in 1 2 3; do run "3 5.7K scale_vaapi h264_vaapi" $i ffmpeg -v error -hwaccel vaapi -hwaccel_device $DEV -hwaccel_output_format vaapi -i $CLIP -vf scale_vaapi=w=3840:h=1920 -c:v h264_vaapi -t 20 -y $OUT/s3h264-$i.mp4; done
echo; echo "DONE all stages, no kernel fault line" >> $MD
