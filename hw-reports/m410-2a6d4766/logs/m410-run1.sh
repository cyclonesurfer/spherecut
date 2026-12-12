#!/bin/bash
cd /home/pat/spherecut
for v in $(env | grep -o '^SPHERECUT_[A-Z_]*'); do unset $v; done
C=$(git rev-parse --short HEAD)
date
/usr/bin/time -f "wall %e s" gnome-session-inhibit --inhibit idle:suspend --reason "Spherecut M4.10 Tier 2" cargo xtask hw-test --samples samples --no-tier1 --out hw-reports/m410-$C/odin-$C.md
echo "exit $?"
date
