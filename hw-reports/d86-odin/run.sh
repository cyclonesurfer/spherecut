#!/bin/bash
# D86's owed rows on odin, at main: rung 4 and rung 5 on the hardware adapter, then H7 by pictures.
# Start under setsid; guard.sh kills this process group at the first amdgpu fault in the kernel log.
# Usage: run.sh [--no-rungs]
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
export CARGO_BUILD_JOBS=8
L=target/d86-logs; P=$L/progress.log
C=$(git rev-parse --short HEAD); R=hw-reports/m3stack-70bf6c3d/d86-$C; O=/tmp/d86-h7
mkdir -p "$R" "$O"
note() { echo "$(date -u +%FT%TZ) $*" >> "$P"; sync "$P"; }
locked() { loginctl show-session "$(loginctl | awk '/seat0/{print $1; exit}')" -p LockedHint; }
ps -o pgid= $$ | tr -d ' ' > $L/run.pgid
note "=== run.sh at $(git log --oneline -1 | cut -c1-70) pgid $(cat $L/run.pgid) $(locked)"
s=$(date +%s); cargo build --release -p spherecut-cli --bin spherecut > $L/build.log 2>&1; rc=$?
note "build exit=$rc wall=$(( $(date +%s)-s ))s"
[ $rc -ne 0 ] && { note "=== run.sh stopped: the build failed"; exit 1; }
if [ "$1" != "--no-rungs" ]; then
  note "START rungs $(locked)"; s=$(date +%s)
  # --no-tier1: never the whole Tier 1 on odin (12-10's display-engine crash).
  cargo xtask hw-test --no-tier1 --only tier2_export::rung4_on_the_hardware_adapter \
    --only stitch::rung5_on_the_hardware_adapter --out "$R/odin-$C-rungs.md" > $L/rungs.log 2>&1
  note "END rungs exit=$? wall=$(( $(date +%s)-s ))s $(locked)"
fi
C8=$(realpath "$(find samples -name '*_00_008.insv' | head -1)"); note "C8=$C8"
note "START H7 $(locked)"; s=$(date +%s)
python3 -I $L/h7.py --spherecut "$PWD/target/release/spherecut" --clip "$C8" --out "$O" > $L/h7.log 2>&1
note "END H7 exit=$? wall=$(( $(date +%s)-s ))s $(locked)"
mkdir -p "$R/h7" && cp "$O"/*.json "$O"/*.spherecut "$O"/*.time "$O"/*.log "$O"/md5.txt $L/h7.log "$R/h7/" 2>/dev/null
note "=== run.sh done"
