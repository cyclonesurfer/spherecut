#!/bin/bash
# 4624000: Part A (360 determinism) and Part B (rung 5, rung 4 other-driver misses). guard5 kills this group.
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
export CARGO_BUILD_JOBS=8
L=target/m3stack-logs; P=$L/progress.log; R=hw-reports/m3stack-70bf6c3d
note() { echo "$(date -u +%FT%TZ) $*" >> "$P"; sync "$P"; }
lk() { loginctl show-session $(loginctl | awk '/seat0/{print $1; exit}') -p LockedHint; }
note "=== m3f.sh at $(git log --oneline -1 | cut -c1-60) pgid $(ps -o pgid= $$ | tr -d ' ')"
s=$(date +%s); cargo build --release -p spherecut-cli --bin spherecut > $L/f-build.log 2>&1; note "build exit=$? wall=$(( $(date +%s)-s ))s"
B=$PWD/target/release/spherecut; O=/tmp/m3stack-h7
C8=$(realpath $(find samples -name '*_00_008.insv' | head -1)); D=$(dirname $C8)
for i in 1 2 3; do note "START A det-vk-$i $(lk)"; /usr/bin/time -v -o $O/det-vk-$i.time sh -c "$B render $O/clip8-360.spherecut -o $O/det-vk-$i.mp4 --range 0..150f --json > $O/det-vk-$i.json"; note "END A det-vk-$i exit=$?"; done
for i in 1 2 3; do note "START A det-sw-$i $(lk)"; /usr/bin/time -v -o $O/det-sw-$i.time sh -c "$B render $O/clip8-360.spherecut -o $O/det-sw-$i.mp4 --range 0..150f --decoder software --json > $O/det-sw-$i.json"; note "END A det-sw-$i exit=$?"; done
note "START A det-ag-1 $(lk)"; /usr/bin/time -v -o $O/det-ag-1.time python3 -I $O/agent_render.py --spherecut $B --read-root $D --write-root $O --project $O/clip8-360.spherecut --output $O/det-ag-1.mp4 --json $O/det-ag-1.json --from 0 --to 5.005 > $O/det-ag-1.out 2>&1; note "END A det-ag-1 exit=$?"
for f in $O/det-*.mp4; do md5sum $f >> $O/det-md5.txt; ffmpeg -v error -i $f -map 0:v -f framemd5 - > $f.framemd5 2>>$L/f-framemd5.err; done
note "A done"
for t in stitch::rung5_on_the_hardware_adapter tier2_export::rung4_on_the_hardware_adapter; do
  g=${t%%::*}; [ $g = stitch ] && g=stitch_rung5; [ $g = tier2_export ] && g=tier2_export_rung4
  note "START B $g $(lk)"; s=$(date +%s)
  cargo xtask hw-test --samples samples --no-tier1 --only $t --out $R/odin-4624000-$g.md > $L/f-$g.log 2>&1; rc=$?
  note "END B $g exit=$rc wall=$(( $(date +%s)-s ))s [$(grep -m1 -oE 'Tier 2: [0-9]+ passed, [0-9]+ failed, [0-9]+ skipped' $L/f-$g.log)]"
done
note "=== m3f.sh done"
