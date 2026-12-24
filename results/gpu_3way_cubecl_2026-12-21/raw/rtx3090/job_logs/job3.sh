while ! grep -q JOB2-DONE /root/job2.log; do sleep 2; done
. ~/.cargo/env; cd /root/theta; export CARGO_TARGET_DIR=/root/theta-target THETA_CUBECL_RUNTIME=cuda; F="--features gpu-cubecl,gpu-cubecl-cuda"
O=/root/out/raw; mkdir -p /root/out/raw/contraction; O=$O/contraction
cp $CARGO_TARGET_DIR/release/examples/gpu3_cubecl_bench /root/bench_oldprod
cp /root/df_old_product.rs crates/theta-postflop/src/gpu_df_cube.rs; touch crates/theta-postflop/src/gpu_df_cube.rs
cargo test --release --locked -p theta-postflop $F --lib -- gpu_df_cubecl --nocapture --test-threads 1 > $O/canary_old_product.txt 2>&1; echo "old product canary exit $?"
grep -E 'df canary|panicked|breaks|test result|^error' $O/canary_old_product.txt
cp /root/df_fixed.rs crates/theta-postflop/src/gpu_df_cube.rs; touch crates/theta-postflop/src/gpu_df_cube.rs
cargo test --release --locked -p theta-postflop $F --lib -- gpu3_cubecl gpu_df_cubecl gpu3_router --nocapture --test-threads 1 > $O/tests_fixed.txt 2>&1; echo "fixed tests exit $?"
grep -E 'df canary|panicked|breaks|test result|^error|terminals [0-9]|contract' $O/tests_fixed.txt
cargo build --release --locked -p theta-postflop $F --example gpu3_cubecl_bench 2>&1 | tail -1
for rep in 1 2 3; do for v in "oldprod /root/bench_oldprod" "fixed $CARGO_TARGET_DIR/release/examples/gpu3_cubecl_bench"; do set -- $v; echo "turn $1: $(CPU=0 $2 turn 60 2>&1 | grep -oE '[0-9.]* s per iter')"; done; done | tee $O/speed_turn.txt
echo JOB3-DONE
