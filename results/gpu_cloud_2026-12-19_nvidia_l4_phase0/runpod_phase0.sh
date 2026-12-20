#!/bin/bash
# theta phase-0 GPU check on a Runpod pod (public repo only, no keys). Prints everything to the log.
echo "=== THETA PHASE0 START $(date -u +%FT%TZ)"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq && apt-get install -y -qq --no-install-recommends git curl ca-certificates build-essential pkg-config libvulkan1 vulkan-tools jq time >/dev/null
# NVIDIA Vulkan ICD (the container toolkit mounts the driver's libGLX_nvidia with NVIDIA_DRIVER_CAPABILITIES=all)
if ! ls /usr/share/vulkan/icd.d/nvidia_icd.json /etc/vulkan/icd.d/nvidia_icd.json >/dev/null 2>&1; then
  mkdir -p /usr/share/vulkan/icd.d
  echo '{"file_format_version":"1.0.0","ICD":{"library_path":"libGLX_nvidia.so.0","api_version":"1.3"}}' > /usr/share/vulkan/icd.d/nvidia_icd.json
fi
nvidia-smi
echo "=== VULKAN"; vulkaninfo --summary 2>&1 | head -60
nproc; free -g
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -q
. /root/.cargo/env
git clone -q https://github.com/kkhuong/theta /root/theta && cd /root/theta && git log -1 --format='commit %H %s'
echo "=== TESTS (THETA_GPU_TEST=1: a missing adapter fails)"
THETA_GPU_TEST=1 cargo test --release --locked -p theta-postflop --features gpu-wgpu --lib -- gpu_wgpu subtree_plan --nocapture --test-threads 1 2>&1 | grep -Ei "adapter|test result|FAILED|panicked|passed|failed|vendor|device" | head -80
echo "=== BUILD CLI"
cargo build --release --locked -p theta-cli --features gpu-wgpu 2>&1 | tail -3
T=target/release/theta
R='22+,A2s+,K2s+,Q5s+,J7s+,T7s+,97s+,86s+,75s+,65s,54s,A2o+,K8o+,Q9o+,J9o+,T9o'
I='22+,A2s+,K5s+,Q8s+,J8s+,T8s+,98s,87s,76s,65s,A7o+,KTo+,QTo+,JTo'
spot() { # name board bets iterations
  echo "{\"board\":\"$2\",\"pot\":100,\"stack\":400,\"oop_range\":\"$R\",\"ip_range\":\"$I\",\"bets\":$3,\"max_iterations\":$4,\"accuracy\":0,\"cache\":false}"
}
RB='{"river":{"bet":"33,75,150","raise":"100"}}'
TB='{"turn":{"bet":"33,75","raise":"100"},"river":{"bet":"33,75,150","raise":"100"}}'
for s in "river Kh7d2c5s9h $RB 1000" "turn Kh7d2c5s $TB 200"; do
  set -- $s
  for st in f32 compact; do
    for d in cpu gpu cpu gpu; do
      a=$(spot $1 $2 "$3" $4 | jq -c --arg d $d --arg st $st '. + {device:$d} + (if $st=="compact" then {storage:"compact"} else {} end)')
      /usr/bin/time -f "wall_s %e maxrss_kb %M" $T --json call postflop_solve "$a" > out.json 2> time.txt
      echo "RESULT spot=$1 storage=$st device=$d $(tail -1 time.txt) $(jq -c '{dev:.run.device,kernel:.run.gpu_kernel,note:(.run.gpu_kernel_note // .run.device_note),it:.iterations,expl:.exploitability_pct,ev:.game_value,ms:.elapsed_ms}' out.json)"
    done
  done
done
echo "=== TUNE"
$T tune --thorough --no-save 2>&1 | tail -80
echo "=== THETA PHASE0 DONE $(date -u +%FT%TZ)"
