#!/bin/bash
# Switch the leaf-net data run live (the owner 2026-12-20): bash results/leafnet_fgs_2026-12-20/mac_mode.sh day|night|max|off
#   day 4 workers (while the owner plays) · night 8 · max 10 (the whole Mac) · off stops (the GPU workers too; GPU=1 adds
#   a GPU worker to any mode, mac_data.sh).
# Stopping is safe at any moment (a resumed mode goes on after its own last line; each mode has its own spot numbers).
# The 21:55 CubeCL pause and the 08:00 training (mac_switch2.sh) follow whichever mode runs.
set -u
cd "$(dirname "$0")/../.." || exit 1
D=results/leafnet_fgs_2026-12-20; O=$D/mac_data
m=${1:?day, night, max or off}
pkill -f "mac_data.sh (day|night|max)"; pkill -f "leafnet_data $O/data_"; sleep 2
[ "$m" = off ] && { echo "leaf-net data stopped"; exit 0; }
nohup bash $D/mac_data.sh "$m" >> $O/mode_$m.out 2>&1 &
sleep 5; echo "mode $m: $(pgrep -f "leafnet_data $O/data_.*_${m}_w" | wc -l | tr -d ' ') workers"
