#!/bin/bash
# 03916c5 checks: doctor once, doctor x10, the owed groups, fit-matrix. Started under setsid; guard4 kills this group.
cd /home/pat/spherecut || exit 1
for v in $(env | grep -oE '^SPHERECUT_[A-Z_]*'); do unset "$v"; done
export CARGO_BUILD_JOBS=8
L=target/m3stack-logs; P=$L/progress.log
note() { echo "$(date -u +%FT%TZ) $*" >> "$P"; sync "$P"; }
note "=== m3d.sh at $(git log --oneline -1 | cut -c1-70) pgid $(ps -o pgid= $$ | tr -d ' ')"
s=$(date +%s); cargo build --release --bin spherecut > $L/d-build.log 2>&1; note "build exit=$? wall=$(( $(date +%s)-s ))s"
target/release/spherecut doctor > $L/d-doctor-1.txt 2>&1; note "doctor 1 exit=$?"
target/release/spherecut doctor --json > $L/d-doctor-1.json 2>&1; note "doctor 1 json exit=$?"
: > $L/d-doctor10.txt
for i in $(seq 1 10); do
  t0=$(date +%s.%N); st=$(date -u +%T); target/release/spherecut doctor > /dev/null 2>$L/d-doctor-err.txt; rc=$?
  echo "$i $st exit=$rc $(echo "$(date +%s.%N) - $t0" | bc | xargs printf %.2f)s $(head -c 200 $L/d-doctor-err.txt | tr '\n' ' ')" >> $L/d-doctor10.txt
done
note "doctor x10 done"
$L/run_groups3.sh $L/d.txt
s=$(date +%s); note "START fit-matrix"
cargo xtask fit-matrix > $L/d-fit-matrix.log 2>&1; note "END fit-matrix exit=$? wall=$(( $(date +%s)-s ))s"
note "=== m3d.sh done"
