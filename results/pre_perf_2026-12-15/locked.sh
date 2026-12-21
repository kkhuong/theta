#!/bin/bash
# Runs a command while holding the shared benchmark lock (~/Code/.bench_lock, theta/CLAUDE.md):
# waits until no one holds it, takes it, runs the command, and removes the lock only if it is ours.
lock=/Users/kkhuong/Code/.bench_lock
until mkdir "$lock" 2>/dev/null; do sleep 5; done
tag="W30 pre-perf $$ $(date +%s)"
echo "$tag" > "$lock/owner"
"$@"
status=$?
[ "$(cat "$lock/owner" 2>/dev/null)" = "$tag" ] && rm -rf "$lock"
exit $status
