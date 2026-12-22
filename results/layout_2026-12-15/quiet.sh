#!/bin/bash
# Wait for a quiet machine, then take the benchmark lock: no rustc / cargo running, the 1-minute
# load under 3, and ~/Code/.bench_lock free (taken with mkdir). Release it with
# `rmdir ~/Code/.bench_lock` after the run.
while true; do
  if ! pgrep -q rustc && ! pgrep -qx cargo; then
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    if awk "BEGIN {exit !($load < 3)}" && mkdir "$HOME/Code/.bench_lock" 2>/dev/null; then
      if pgrep -q rustc; then rmdir "$HOME/Code/.bench_lock"; else break; fi
    fi
  fi
  sleep 15
done
echo "quiet, lock taken $(date +%T), load $(sysctl -n vm.loadavg)"
