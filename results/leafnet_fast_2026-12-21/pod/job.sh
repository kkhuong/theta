#!/bin/bash
# Runs INSIDE a Runpod CPU pod (results/leafnet_fgs_2026-12-20/pod/pod.sh launches it): installs Rust, clones the
# public mirror at THETA_COMMIT, applies the branch's patch (THETA_PATCH_B64: gzip + base64 of a `git diff` against
# that commit), builds the example THETA_EXAMPLE (release) and runs THETA_RUN (a command line, run from the checkout
# with BIN set to the examples folder, OUT to the results folder). Prints the machine, the run's log and OUT as a base64
# tarball between THETA-RESULTS markers (scripts/gpu-cloud/README.md, "How results come back"), idles
# THETA_IDLE_MINUTES (20) so the log can be read, exits (pod.sh terminates the pod). No key ever reaches the pod.
set -u
say() { echo "=== $(date -u +%H:%M:%S) $*"; }
export DEBIAN_FRONTEND=noninteractive
say "setup"
apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git >/dev/null
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
. "$HOME/.cargo/env"
# Only the one commit (results/leafnet_fast_2026-12-21: a full clone of the mirror ran at ~8 MB/min and never finished).
rm -rf /opt/theta && mkdir -p /opt/theta && cd /opt/theta && git init -q && git remote add origin https://github.com/kkhuong/theta \
  && git fetch -q --depth 1 origin "$THETA_COMMIT" && git checkout -q FETCH_HEAD || exit 1
echo "$THETA_PATCH_B64" | base64 -d | gunzip > /tmp/branch.patch && git apply --whitespace=nowarn /tmp/branch.patch || { say "patch failed"; exit 1; }
OUT=/opt/out; mkdir -p $OUT
{ echo "commit $THETA_COMMIT + patch $(sha256sum /tmp/branch.patch | cut -c1-16)"; nproc; lscpu | grep -E "Model name|^CPU\(s\)|Thread|Core|Socket"; free -g | head -2; rustc --version; } | tee $OUT/machine.txt
say "build"
t0=$(date +%s)
for ex in $THETA_EXAMPLE; do  # "example" (theta-api) or "crate:example"
  case $ex in
    bin:*) cargo build --release -p "${ex#bin:}" 2>&1 | grep -E "^error|-->|Finished" | head -20; continue ;;
    *:*) pkg=${ex%%:*}; ex=${ex#*:} ;;
    *) pkg=theta-api ;;
  esac
  cargo build --release -p "$pkg" --example "$ex" 2>&1 | grep -E "^error|^warning: unused|-->|Finished" | head -40
done
echo "build seconds $(( $(date +%s) - t0 ))" | tee -a $OUT/machine.txt
export BIN=/opt/theta/target/release/examples OUT
say "run"
t0=$(date +%s)
timeout $(( ${THETA_RUN_MINUTES:-90} * 60 )) bash -c "$THETA_RUN" > $OUT/run.log 2>&1
echo "run exit $? seconds $(( $(date +%s) - t0 ))" | tee -a $OUT/machine.txt
tail -40 $OUT/run.log
say "results"
name=leafnet_fast_pod_$(date -u +%H%M%S)
tar czf /tmp/$name.tgz -C $OUT .
echo "=====THETA-RESULTS-BEGIN $name.tgz sha256=$(sha256sum /tmp/$name.tgz | cut -d' ' -f1)====="
base64 -w 1000 /tmp/$name.tgz
echo "=====THETA-RESULTS-END====="
sleep $(( ${THETA_IDLE_MINUTES:-20} * 60 ))
