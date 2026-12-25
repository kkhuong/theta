cd /opt/theta; exec > /root/out/run3.log 2>&1
. ~/.cargo/env
export THETA_DATA_DIR=/opt/theta/crates/theta-preflop/data THETA_GPU_ADAPTER=nvidia WGPU_BACKEND=vulkan
BIN=/root/target/release/examples; OUT=/root/out/run3; mkdir -p $OUT/raw; cp /root/out/run2/machine.txt $OUT
grep -E 'deviceName|driverInfo' /root/out/vulkaninfo.txt >> $OUT/machine.txt
MIN=640
for rt in cuda wgpu; do THETA_CUBECL_RUNTIME=$rt timeout 300 "$BIN/fgs_gpu_bench" thresholds 2>&1 | tee $OUT/micro_$rt.txt; done
one() { local name=$1 spot=$2 depth=$3 reps=$4; shift 4
  env FGS_BENCH_DUMP="$OUT/raw/$name.dump" "$@" timeout 300 "$BIN/fgs_bench" "$spot" "$depth" "$reps" > "$OUT/raw/$name.txt" 2>&1 || echo "$name FAILED"
  sed "s/^/$name: /" "$OUT/raw/$name.txt" | tee -a "$OUT/whole.txt"; }
G="THETA_FGS_DEVICE=gpu"
for s in "ft9 2 3" "ft6 3 3" "ft6 2 5" "ft8nl 2 3" "ft6ko 2 3" "ft9 1 3"; do set -- $s
  one cpu_$1_$2 $1 $2 $3 THETA_FGS_DEVICE=cpu
  one cuda_f64_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=cuda FGS_BENCH_MIN_HANDS=$MIN
  one vulkan_f64_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=f64 FGS_BENCH_MIN_HANDS=1
  one vulkan_df_$1_$2 $1 $2 2 $G THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=df FGS_BENCH_MIN_HANDS=1
done
cd $OUT/raw; for f in cuda_*.dump vulkan_*.dump; do c=cpu_$(basename $f .dump | sed -E 's/^[a-z]+_[a-z0-9]+_//')
 paste -d' ' $c.dump $f | awk -v n=${f%.dump} '$1!="pool"{d=$1-$2;if(d<0)d=-d;if(d>m)m=d;if($1!=$2)k++;t++}END{printf "%s: %d of %d differ, largest gap %.3e\n",n,k,t,m}'; done | tee $OUT/gaps.txt
gzip -f *.dump; echo RUN-DONE
cd /opt/theta; export CARGO_TARGET_DIR=/root/target
for rt in wgpu cuda; do THETA_CUBECL_RUNTIME=$rt THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --no-default-features --features gpu-cubecl,gpu-cubecl-cuda --lib -- fgs::gpu --nocapture --test-threads 1 > $OUT/raw/tests_$rt.txt 2>&1; echo "tests $rt exit $?" | tee -a $OUT/tests.txt; grep -E '^test |test result|players|hands in|panicked' $OUT/raw/tests_$rt.txt >> $OUT/tests.txt; done
echo ALL-DONE
