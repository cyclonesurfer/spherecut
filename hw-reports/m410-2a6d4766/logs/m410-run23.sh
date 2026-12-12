#!/bin/bash
cd /home/pat/spherecut
for v in $(env | grep -o '^SPHERECUT_[A-Z_]*'); do unset $v; done
C=2a6d4766; S=$(realpath samples/insta360-x5)
cargo build --release -p spherecut-cli; echo "build exit $?"
for m in off lock follow; do
  echo "== smoke $m $(date +%T) locked: $(loginctl show-session $(loginctl | awk '/seat0/{print $1; exit}') -p LockedHint)"
  /usr/bin/time -f "wall %e s" gnome-session-inhibit --inhibit idle:suspend --reason "Spherecut M4.10 Tier 2" target/release/spherecut --smoke "$S/VID_20261022_170245_00_009.insv" --smoke-seconds 20 --smoke-yaw 90 --smoke-stabilize $m --smoke-out hw-reports/m410-$C/smoke-009-$m.json --smoke-screenshot hw-reports/m410-$C/smoke-009-$m.png; echo "exit $?"
done
for t in 008 009; do f=$(ls "$S"/VID_*_$t.insv); echo "== telemetry $t $(date +%T)"; /usr/bin/time -v target/release/spherecut call analyze "{\"file\":\"$f\",\"kind\":\"telemetry\"}" --read-root "$S" > hw-reports/m410-$C/telemetry-$t.json 2> hw-reports/m410-$C/telemetry-$t.time; echo "exit $?"; done
echo "== probe $(date +%T)"
target/release/spherecut probe --json "$S"/VID_*.insv > hw-reports/m410-$C/probe-masters.json; echo "exit $?"
echo DONE
