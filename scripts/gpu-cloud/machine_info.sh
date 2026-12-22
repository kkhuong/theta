#!/bin/bash
# The machine behind a pod's results, into FOLDER/pod_machine.txt. runpod.sh runs it at the container's start and before
# every copy of the results; a later run only adds what was missing (the compiler, installed after the start) and puts
# the file back if a job cleared the folder.
#   machine_info.sh FOLDER
F=${THETA_MACHINE_FILE:-/root/.theta-pod-machine.txt}
export PATH="$PATH:${HOME:-/root}/.cargo/bin:/root/.cargo/bin"
if [ ! -s "$F" ]; then
  {
    echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "pod: ${RUNPOD_POD_ID:-unknown}"
    echo "commit: ${THETA_COMMIT:-none given at launch}"
    echo "patch_sha256: $([ -n "${THETA_PATCH_B64:-}" ] && printf %s "$THETA_PATCH_B64" | sha256sum | cut -d' ' -f1 || echo none in the environment)"
    echo "launched_from: ${THETA_LAUNCHED_FROM:-unknown}"
    echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo 2>/dev/null | sed 's/.*: //' | grep . || echo unknown)"
    echo "cpu_threads: $(nproc 2>/dev/null || echo unknown)"
    # The container's share of them (cgroup v2, then v1): microseconds of CPU per period; max or -1 = no limit.
    echo "cpu_quota: $(cat /sys/fs/cgroup/cpu.max 2>/dev/null || cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us 2>/dev/null | tr '\n' ' ' | grep . || echo unknown)"
    echo "memory_kb: $(awk '/MemTotal/ { print $2 }' /proc/meminfo 2>/dev/null | grep . || echo unknown)"
    echo "gpu: $(nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader 2>/dev/null | tr '\n' ';' | grep . || echo none)"
    echo "os: $(. /etc/os-release 2>/dev/null; echo "${PRETTY_NAME:-unknown}"), kernel $(uname -r)"
  } > "$F"
fi
if ! grep -q '^rustc' "$F" && v=$(rustc --version 2>/dev/null); then echo "$v" >> "$F"; fi
if ! grep -q '^cc: ' "$F" && v=$(cc --version 2>/dev/null | head -1) && [ -n "$v" ]; then echo "cc: $v" >> "$F"; fi
mkdir -p "$1" && cp "$F" "$1/pod_machine.txt" && cat "$F"
