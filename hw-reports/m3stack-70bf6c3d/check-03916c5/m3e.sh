#!/bin/bash
# Runs 2 and 3 (rc-m3stack-brief.md) at 03916c5, after m3d.sh. guard4 kills run.pgid, which this sets to its own group.
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
export CARGO_BUILD_JOBS=8
L=target/m3stack-logs; P=$L/progress.log; R=hw-reports/m3stack-70bf6c3d
note() { echo "$(date -u +%FT%TZ) $*" >> "$P"; sync "$P"; }
until grep -q "=== m3d.sh done" $P; do grep -q "GUARD4" $P && exit 1; sleep 20; done
grep -q "GUARD4" $P && exit 1
ps -o pgid= $$ | tr -d ' ' > $L/run.pgid
note "=== m3e.sh (Runs 2, 3) pgid $(cat $L/run.pgid) $(loginctl show-session $(loginctl | awk '/seat0/{print $1; exit}') -p LockedHint)"
# Run 2
s=$(date +%s); cargo build --release -p spherecut-cli --features fit --bin rig-fit > $L/e-build-rigfit.log 2>&1; note "rig-fit build exit=$? wall=$(( $(date +%s)-s ))s"
C8=$(find samples -name '*_00_008.insv' | head -1); note "C8=$C8"
note "START Run 2 rig-fit"
/usr/bin/time -v target/release/rig-fit $C8 --frames 0:300:30 --kind wall --wall 1.5 --clutter 3:5 --json /tmp/m3stack-clip8.json > $R/odin-03916c5-rig-fit-clip8.out 2> $R/odin-03916c5-rig-fit-clip8.time
rc=$?; note "END Run 2 rig-fit exit=$rc"
[ $rc -ne 0 ] && target/release/rig-fit --help > $L/e-rigfit-help.txt 2>&1
# Run 3
s=$(date +%s); cargo build --release -p spherecut-cli --bin spherecut > $L/e-build-spherecut.log 2>&1; note "spherecut build exit=$? wall=$(( $(date +%s)-s ))s"
B=$PWD/target/release/spherecut; O=/tmp/m3stack-h7; C8=$(realpath $C8); D=$(dirname $C8)
h7() { local n=$1; shift; note "START H7 $n $(loginctl show-session $(loginctl | awk '/seat0/{print $1; exit}') -p LockedHint)"; /usr/bin/time -v -o $O/$n.time "$@"; note "END H7 $n exit=$?"; }
h7 cli-flat-yaw90 sh -c "$B render $O/clip8-flat.spherecut -o $O/cli-flat-yaw90.mp4 --json > $O/cli-flat-yaw90.json"
h7 cli-360 sh -c "$B render $O/clip8-360.spherecut -o $O/cli-360.mp4 --json > $O/cli-360.json"
h7 agents-flat-yaw90 python3 -I $O/agent_render.py --spherecut $B --read-root $D --write-root $O --project $O/clip8-flat.spherecut --output $O/agents-flat-yaw90.mp4 --json $O/agents-flat-yaw90.json
h7 agents-360 python3 -I $O/agent_render.py --spherecut $B --read-root $D --write-root $O --project $O/clip8-360.spherecut --output $O/agents-360.mp4 --json $O/agents-360.json
h7 window-flat-yaw90 $B --smoke $C8 --smoke-out $O/window-flat-yaw90.json --smoke-screenshot $O/window-flat-yaw90-screen.png --smoke-seconds 120 --smoke-yaw 90 --smoke-export $O/window-flat-yaw90.mp4 --smoke-export-preset flat-16x9-2160
h7 window-360 $B --smoke $C8 --smoke-out $O/window-360.json --smoke-screenshot $O/window-360-screen.png --smoke-seconds 120 --smoke-export $O/window-360.mp4 --smoke-export-preset 360-3840
: > $O/md5.txt
for f in $O/*.mp4; do ffmpeg -v error -y -ss 1 -i $f -frames:v 1 ${f%.mp4}-still.png >> $L/e-stills.log 2>&1; md5sum $f >> $O/md5.txt; done
mkdir -p $R/h7-03916c5 && cp $O/*.json $O/*.time $O/*.png $O/md5.txt $R/h7-03916c5/ 2>/dev/null
note "=== m3e.sh done"
