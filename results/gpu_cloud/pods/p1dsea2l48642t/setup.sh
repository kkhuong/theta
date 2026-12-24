cd /root; exec > /root/out/setup.log 2>&1
export DEBIAN_FRONTEND=noninteractive
(curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1; echo rust done) &
apt-get install -y -qq --no-install-recommends libvulkan1 zlib1g-dev libzstd-dev libxml2-dev pkg-config >/dev/null; echo apt done
wait
mkdir -p /etc/vulkan/icd.d; [ -e /etc/vulkan/icd.d/nvidia_icd.json ] || echo '{"file_format_version":"1.0.1","ICD":{"library_path":"libGLX_nvidia.so.0","api_version":"1.4.329"}}' > /etc/vulkan/icd.d/nvidia_icd.json
curl -fsS -o /opt/theta/crates/theta-preflop/data/3wh.tdat https://raw.githubusercontent.com/kkhuong/theta/main/crates/theta-preflop/data/3wh.tdat; echo "333811abb29e18688e130cd02b75de2a708a90e4312b01e4ee5bba8aec390d99  /opt/theta/crates/theta-preflop/data/3wh.tdat" | sha256sum -c
. ~/.cargo/env; cd /opt/theta; export CARGO_TARGET_DIR=/root/target
time cargo build --release -p theta-preflop --no-default-features --features gpu-cubecl,gpu-cubecl-cuda --example fgs_bench --example fgs_gpu_bench 2>&1 | tail -3
echo BUILD-DONE
