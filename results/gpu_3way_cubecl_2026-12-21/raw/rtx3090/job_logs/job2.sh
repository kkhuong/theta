while ! grep -q JOB-DONE /root/job.log; do sleep 3; done
cp /root/theta-target/release/examples/gpu3_cubecl_bench /root/bench_prev
rm -rf /root/theta/crates/theta-postflop/examples && mv /root/new/examples /root/theta/crates/theta-postflop/examples
cp /root/new/src/*.rs /root/new/src/*.metal /root/theta/crates/theta-postflop/src/
. ~/.cargo/env; cd /root/theta; export CARGO_TARGET_DIR=/root/theta-target; F="--features gpu-cubecl,gpu-cubecl-cuda"
touch crates/theta-postflop/src/*.rs
cargo build --release --locked -p theta-postflop $F --example gpu3_cubecl_bench 2>&1 | grep -E '^error|Finished' -A5
export THETA_CUBECL_RUNTIME=cuda
cargo test --release --locked -p theta-postflop $F --lib -- gpu3_cubecl gpu_df_cubecl gpu3_router --nocapture --test-threads 1 > /root/out/raw/final_tests_cuda_df1.txt 2>&1; echo "final tests exit $?"
N=/root/theta-target/release/examples/gpu3_cubecl_bench
cd /root/out/raw
for rep in 1 2 3; do for c in turn flop label; do for v in "prev /root/bench_prev" "new $N"; do set -- $v
echo "$c $1: $(CPU=0 $2 $c 10 2>&1 | grep -oE 'set-up [0-9.]* s|[0-9.]* s per iter' | tr '\n' ' ')"; done; done; done | tee ab_final.txt
CPU=0 PROFILE=1 $N flop 3 2>&1 | grep -E 'set-up|profile' | tee -a ab_final.txt
for x in "river 500" "turn 200" "flop 60" "label 60" "label_wide 60"; do set -- $x; SOLVE=$2 $N $1 2>&1 | grep -E '^solve|^class' | tee -a solve.txt; done
echo JOB2-DONE
