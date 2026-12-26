#!/usr/bin/env bash
# What the wider barrier of the packed rows' encoders costs (results/gpu_visit_race_2026-12-25): 16-bit and compact solves, f32 as the
# control (it has no encoder), before against after, in rotated runs; the answers' bits must be the same.
#
#   scripts/gpu-encoder-barrier-ab.sh BEFORE [REPS] [OUTDIR]      BEFORE: the commit before the fix (default: its parent on this branch)
#
# A Mac: the native Metal kernel. Elsewhere: CUDA (its LLVM is a big build). Alone on the machine; about 5 minutes after two release builds
# (an estimate: never run). One line per run; the last lines are the medians, ms per iteration.
set -euo pipefail
cd "$(dirname "$0")/.."
FIX=$(git log -1 --format=%H --grep='the packed rows. encoders' -- crates/theta-postflop/src/gpu_cubecl.rs)
BEFORE=${1:-$FIX^}; REPS=${2:-5}; OUT=${3:-/tmp/encoder_barrier}
if [ "$(uname -s)" = Darwin ]; then FEATURES=gpu,gpu-cubecl,gpu-cubecl-metal; KERNEL=metal_sub; else FEATURES=gpu-cubecl,gpu-cubecl-cuda; KERNEL=cc_cuda; fi
# Python as in bench.sh: `snake` on a Mac that has it, else python3 / python. (Asked before the builds; no loop inside ${..}: bash 3.2.)
PY=${BENCH_PYTHON:-}
if [ -z "$PY" ]; then for p in snake python3 python; do if "$p" -c '' 2> /dev/null; then PY=$p; break; fi; done; fi
if [ -z "$PY" ]; then echo "no Python for the medians (snake, python3 or python; or set BENCH_PYTHON)" >&2; exit 2; fi
OLD=$(mktemp -d)/before
mkdir -p "$OUT"; : > "$OUT/runs.txt"
git worktree add -q --detach "$OLD" "$BEFORE"
trap 'git worktree remove --force "$OLD"' EXIT
T=${CARGO_TARGET_DIR:-$PWD/target}
prefix=$(git rev-parse --show-prefix)
(cd "$OLD/$prefix" && CARGO_TARGET_DIR="$T-before" cargo build --release --locked -p theta-postflop --features "$FEATURES" --example cubecl_bench)
CARGO_TARGET_DIR="$T" cargo build --release --locked -p theta-postflop --features "$FEATURES" --example cubecl_bench
for spec in "river 2000" "turn 400" "turn_big 100" "flop 60"; do
  read -r spot iters <<< "$spec"
  for storage in f32 16 compact; do
    for r in $(seq "$REPS"); do
      sides="before after"; [ $((r % 2)) = 0 ] && sides="after before"
      for side in $sides; do
        bin="$T/release/examples/cubecl_bench"; [ "$side" = before ] && bin="$T-before/release/examples/cubecl_bench"
        echo "$side $spot $storage $("$bin" "$spot" "$iters" plain "$storage" "$KERNEL" 2>>"$OUT/errors.txt" | grep RESULT)" | tee -a "$OUT/runs.txt"
      done
    done
  done
done
"$PY" - "$OUT/runs.txt" <<'P' || echo "no medians: see $OUT/runs.txt and $OUT/errors.txt"
import json, statistics, sys
runs = {}
for line in open(sys.argv[1]):
    side, spot, storage, rest = line.split(" ", 3)
    runs.setdefault((spot, storage), {}).setdefault(side, []).append(json.loads(rest[rest.index("{"):]))
for (spot, storage), s in runs.items():
    ms = {k: statistics.median(r["ms_per_iter"] for r in v) for k, v in s.items()}
    same = len({r["bits"] for v in s.values() for r in v}) == 1
    print(f"{spot} {storage}: before {ms['before']:.4f}, after {ms['after']:.4f} ms per iteration, {100 * (ms['after'] / ms['before'] - 1):+.1f} %, bits {'the same' if same else 'DIFFER'}")
P
