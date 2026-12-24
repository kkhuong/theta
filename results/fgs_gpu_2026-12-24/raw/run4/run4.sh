exec > /root/out/run4.log 2>&1
until grep -q ALL-DONE /root/out/run3.log; do sleep 1; done
. ~/.cargo/env; cd /opt/theta; tar xzf /root/delta2.tgz; touch crates/theta-preflop/src/fgs.rs crates/theta-runtime/src/lib.rs; export CARGO_TARGET_DIR=/root/target
cargo build --release -p theta-preflop --no-default-features --features gpu-cubecl,gpu-cubecl-cuda --example fgs_bench --example fgs_gpu_bench > /root/out/build4.log 2>&1; echo BUILD-DONE
export THETA_DATA_DIR=/opt/theta/crates/theta-preflop/data THETA_GPU_ADAPTER=nvidia WGPU_BACKEND=vulkan
BIN=/root/target/release/examples; OUT=/root/out/run4; mkdir -p $OUT/raw; cp /root/out/run3/machine.txt $OUT
for rt in cuda wgpu; do THETA_CUBECL_RUNTIME=$rt timeout 300 "$BIN/fgs_gpu_bench" thresholds 2>&1 | grep -v "ICM" | tee $OUT/micro_$rt.txt; done
one() { local name=$1 spot=$2 depth=$3 reps=$4; shift 4
  env FGS_BENCH_DUMP="$OUT/raw/$name.dump" "$@" timeout 300 "$BIN/fgs_bench" "$spot" "$depth" "$reps" > "$OUT/raw/$name.txt" 2>&1 || echo "$name FAILED"
  sed "s/^/$name: /" "$OUT/raw/$name.txt" | tee -a "$OUT/whole.txt"; }
G="THETA_FGS_DEVICE=gpu FGS_BENCH_MIN_HANDS=640"
for s in "ft9 2 5" "ft6 3 5" "ft6 2 5" "ft8nl 2 3"; do set -- $s
  one cpu_$1_$2 $1 $2 3 THETA_FGS_DEVICE=cpu
  one cuda_f64_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=cuda
  one vulkan_f64_$1_$2 $1 $2 3 $G THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=f64
done
cd $OUT/raw; for f in cuda_*.dump vulkan_*.dump; do c=cpu_$(basename $f .dump | sed -E 's/^[a-z]+_[a-z0-9]+_//')
 paste -d' ' $c.dump $f | awk -v n=${f%.dump} '$1!="pool"{d=$1-$2;if(d<0)d=-d;if(d>m)m=d;if($1!=$2)k++;t++}END{printf "%s: %d of %d differ, largest gap %.3e\n",n,k,t,m}'; done | tee $OUT/gaps.txt
gzip -f *.dump; echo ALL-DONE
