#!/bin/bash
# iso3: Spherecut's way around the VCN hang. Ring reset only -> skip rest of stage, wait 30 s, next stage.
# Full GPU reset or lost session -> stop everything.
cd /home/pat/spherecut
L=target/m3stack-logs; OUT=$L/iso3-out; MD=$L/iso3.md; K=$L/kernel-iso3.log; LOG=$L/iso3-run-details.log
INSV=target/hw-media/pair-hevc8-2880-2997-noisy-20s.insv
CLIP=target/hw-media/hevc8-5k7-30fps-noisy-20s.mp4
DEV=/dev/dri/renderD128
RING='page fault|ring .* timeout|ring reset|wedged|vcn.*(hang|timeout)|guilty'
FULL='MODE1|gpu reset begin|GPU reset|VRAM is lost|reset failed'
SESS0=$(loginctl show-session "$(loginctl | awk '/seat0/{print $1; exit}')" -p Id --value)
SHELL0=$(pgrep -x gnome-shell | head -1)
mkdir -p $OUT; : > $K; : > $LOG
journalctl -k -f -n 0 -o short-iso-precise --no-pager >> $K 2>&1 &
JP=$!; trap 'kill $JP 2>/dev/null' EXIT
sleep 1
FC264="[0:v:0][0:v:1]hstack=inputs=2,scale=3840:1920,format=yuv420p[v]"
FCUP="[0:v:0][0:v:1]hstack=inputs=2,scale=3840:1920,format=nv12,hwupload[v]"
{ echo "# iso3"; echo; echo "insv: $INSV (2 HEVC 2880x2880 29.97 fps). Stage D background: $CLIP. Render node $DEV."
  echo "kernel $(uname -r), $(ffmpeg -version | head -1 | cut -d' ' -f1-3), session $SESS0, gnome-shell $SHELL0"
  echo; echo "Stage C precheck: \`ffmpeg -encoders | grep vulkan\`: $(ffmpeg -hide_banner -encoders 2>/dev/null | grep -i vulkan | awk '{print $2}' | paste -sd' ')."
  echo "vulkaninfo GPU0 $(vulkaninfo --summary 2>/dev/null | grep -m1 deviceName | sed 's/.*= //'): $(vulkaninfo 2>/dev/null | grep -oE 'VK_KHR_video_encode_h26[45]' | sort -u | paste -sd' ') (no RADV_PERFTEST needed)"
  echo "Every command runs with \`-hide_banner -nostats -v info\` in place of \`-v error\` (ffmpeg 8.1 prints -benchmark's lines only at info level); full stderr per run is in iso3-run-details.log."; echo; echo "| stage | run | start (UTC) | exit | frames | wall s | fps | bench rtime/utime/maxrss | kernel lines |"
  echo "|---|---|---|---|---|---|---|---|---|"; } > $MD
STAGE_SKIP=""
fullcheck() { # 0 if full reset or session lost
  grep -Eqi "$FULL" $K && return 0
  [ "$(loginctl show-session $SESS0 -p State --value 2>/dev/null)" = "active" ] || [ "$(loginctl show-session $SESS0 -p State --value 2>/dev/null)" = "online" ] || return 0
  pgrep -x gnome-shell >/dev/null || return 0
  return 1
}
run() { # stage run cmd...
  local st=$1 n=$2; shift 2
  [ "$STAGE_SKIP" = "$st" ] && return
  local before=$(wc -l < $K) t0=$(date +%s.%N) start=$(date -u +%H:%M:%S)
  rm -f $OUT/prog.txt
  setsid "$@" -progress $OUT/prog.txt > $OUT/stderr.txt 2>&1 & local p=$!
  while kill -0 $p 2>/dev/null; do
    if tail -n +$((before+1)) $K | grep -Eqi "$RING|$FULL"; then sleep 3; kill -9 -$p 2>/dev/null; fi
    sleep 1
  done
  wait $p; local rc=$?
  sleep 2
  local w=$(echo "$(date +%s.%N) - $t0" | bc)
  local fr=$(grep -oE '^frame=[0-9]+' $OUT/prog.txt 2>/dev/null | tail -1 | cut -d= -f2)
  local fps=$( [ -n "$fr" ] && echo "scale=1; $fr / $w" | bc )
  local bench=$(grep -oE 'bench: (utime|rtime|maxrss)=[^ ]*' $OUT/stderr.txt | sed 's/bench: //' | paste -sd' ')
  local kl=$(tail -n +$((before+1)) $K | grep -i amdgpu | sed 's/|/\\|/g' | head -20 | paste -sd'<' | sed 's/</<br>/g')
  echo "| $st | $n | $start | $rc | ${fr:-?} | $(printf %.1f $w) | ${fps:-?} | ${bench:-?} | ${kl:-none} |" >> $MD
  { echo "== $st run $n: $*"; cat $OUT/stderr.txt; } >> $LOG
  rm -f $OUT/*.mp4
  if fullcheck; then echo; echo "STOPPED at $st run $n: full GPU reset or lost session" >> $MD; exit 3; fi
  if tail -n +$((before+1)) $K | grep -Eqi "$RING"; then
    echo "  (ring reset in $st run $n: rest of stage $st skipped, 30 s wait)" >> $MD; STAGE_SKIP=$st; sleep 30
  fi
}
# -v info, not error: ffmpeg 8.1 prints -benchmark's bench lines at info level only
FF="ffmpeg -hide_banner -nostats -v info -benchmark"
# Stage B: timing, GPU decode only, software encode
run B1 1 $FF -hwaccel vulkan -i $INSV -filter_complex "$FC264" -map "[v]" -c:v libx264 -preset medium -crf 18 -t 20 -y $OUT/b1.mp4
run B2 1 $FF -hwaccel vulkan -i $INSV -filter_complex "$FC264" -map "[v]" -c:v libx264 -preset veryfast -crf 18 -t 20 -y $OUT/b2.mp4
run B3 1 $FF -hwaccel vulkan -i $INSV -filter_complex "$FC264" -map "[v]" -c:v libx265 -preset fast -crf 20 -t 5 -y $OUT/b3.mp4
run B4 1 $FF -i $INSV -map 0:v:0 -map 0:v:1 -t 20 -f null -
# Stage A: VCN encode alone, software decode
A264=($FF -init_hw_device vaapi=va:$DEV -filter_hw_device va -i $INSV -filter_complex "$FCUP" -map "[v]" -c:v h264_vaapi -rc_mode VBR -b:v 60M -maxrate 90M -t 20 -y)
for i in 1 2 3 4 5; do run "A h264_vaapi" $i "${A264[@]}" $OUT/a264-$i.mp4; done
for i in 1 2 3; do run "A hevc_vaapi" $i $FF -init_hw_device vaapi=va:$DEV -filter_hw_device va -i $INSV -filter_complex "$FCUP" -map "[v]" -c:v hevc_vaapi -rc_mode VBR -b:v 60M -maxrate 90M -t 20 -y $OUT/a265-$i.mp4; done
# Stage C: RADV only
for i in 1 2 3; do run "C h264_vulkan" $i $FF -init_hw_device vulkan=vk:0 -filter_hw_device vk -hwaccel vulkan -hwaccel_device vk -i $INSV -filter_complex "$FCUP" -map "[v]" -c:v h264_vulkan -t 20 -y $OUT/c-$i.mp4; done
# Stage D: two processes, background VA-API decode of the 5.7K clip
for i in 1 2 3; do
  [ "$STAGE_SKIP" = "D two processes" ] && break
  setsid ffmpeg -v error -hwaccel vaapi -hwaccel_device $DEV -stream_loop 2 -i $CLIP -t 60 -f null - > $OUT/bg.txt 2>&1 & BG=$!
  sleep 2
  run "D two processes" $i "${A264[@]}" $OUT/d-$i.mp4
  kill -TERM -$BG 2>/dev/null; sleep 1; kill -9 -$BG 2>/dev/null; wait $BG 2>/dev/null
  { echo "== D run $i background stderr:"; cat $OUT/bg.txt; } >> $LOG
done
echo; echo "DONE all stages" >> $MD
