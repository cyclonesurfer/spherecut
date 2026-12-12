#!/bin/bash
# Reruns the passing M4 rows of run 1 with --nocapture, for their printed lines and wall times.
cd /home/pat/spherecut
for v in $(env | grep -o '^SPHERECUT_[A-Z_]*'); do unset $v; done
export SPHERECUT_SAMPLES=/home/pat/spherecut/samples SPHERECUT_BENCH_OUT=/tmp/m410-rerun-bench.tsv SPHERECUT_GUI_OUT=/tmp/m410-rerun-gui SPHERECUT_PERF_MEDIA=/home/pat/spherecut/target/hw-media
mkdir -p /tmp/m410-rerun-gui
run() { pkg=$1; kind=$2; tgt=$3; shift 3
  for t in "$@"; do
    echo "===== $pkg $tgt $t  $(date +%T) locked: $(loginctl show-session $(loginctl | awk '/seat0/{print $1; exit}') -p LockedHint)"
    s=$(date +%s.%N)
    gnome-session-inhibit --inhibit idle:suspend --reason "Spherecut M4.10 Tier 2" cargo test --release --color never -p $pkg $kind $tgt -- --ignored --exact $t --nocapture --test-threads=1 2>&1 | grep -vE "^\s+(Compiling|Finished|Running)"
    echo "===== exit ${PIPESTATUS[0]} wall $(echo "$(date +%s.%N) - $s" | bc) s"
  done; }
run spherecut-render --test stabilize stabilized_lock_holds_frame_0_on_radv
run spherecut-cli --test tier2_sync samples_sync_finds_delta_and_mount_on_009_and_measures_010
run spherecut-motion --test tier2_samples bias_on_the_tripod free_turns_slower_than_the_camera_through_flips heading_meets_the_facing_after_flips horizon_against_the_accelerometer
run spherecut-media --test tier2_motion samples_clip_motion_cost samples_media_motion_levels_take_008
run spherecut-media --test motion clip_motion_cost_on_ten_synthetic_minutes
run spherecut-camera --test tier2_imu samples_imu_parses
run spherecut-motion --lib "" stabilize::tests::free_continuity_margins
echo RERUN-DONE
