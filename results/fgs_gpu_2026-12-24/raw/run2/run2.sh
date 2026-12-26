cd /opt/theta; exec > /root/out/run2.log 2>&1
export THETA_DATA_DIR=/opt/theta/crates/theta-preflop/data THETA_GPU_ADAPTER=nvidia WGPU_BACKEND=vulkan
BIN=/root/target/release/examples; OUT=/root/out/run2; mkdir -p $OUT/raw
{ grep -m1 'model name' /proc/cpuinfo; nproc; cat /sys/fs/cgroup/cpu.max; nvidia-smi --query-gpu=name,driver_version --format=csv,noheader; rustc --version; } > $OUT/machine.txt 2>&1
T=$("$BIN/fgs_bench" icm 6 1 | sed 's/.*threads=\([0-9]*\).*/\1/'); MIN=$((64*T)); echo "threads $T min $MIN" | tee -a $OUT/machine.txt
one() { local name=$1 spot=$2 depth=$3 reps=$4; shift 4
  env FGS_BENCH_DUMP="$OUT/raw/$name.dump" "$@" timeout 300 "$BIN/fgs_bench" "$spot" "$depth" "$reps" > "$OUT/raw/$name.txt" 2>&1
  sed "s/^/$name: /" "$OUT/raw/$name.txt" | tee -a "$OUT/whole.txt"; }
G="THETA_FGS_DEVICE=gpu"
for s in "ft9 2 3" "ft6 3 3" "ft6 2 5" "ft9 1 3" "ft6 1 3"; do set -- $s
  one cpu_$1_$2 $1 $2 $3 THETA_FGS_DEVICE=cpu
  one cuda_f64_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=cuda FGS_BENCH_MIN_HANDS=$MIN
  one vulkan_f64_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=f64
  one vulkan_df_$1_$2 $1 $2 $3 $G THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=df
done
for mb in 128 512 1024; do one cuda_mb${mb}_ft9_2 ft9 2 2 $G THETA_CUBECL_RUNTIME=cuda FGS_BENCH_MIN_HANDS=$MIN FGS_BENCH_BATCH_MB=$mb; done
one cuda_all_ft9_2 ft9 2 2 $G THETA_CUBECL_RUNTIME=cuda
one cuda_df_ft9_2 ft9 2 2 $G THETA_CUBECL_RUNTIME=cuda THETA_FGS_PRECISION=df FGS_BENCH_MIN_HANDS=$MIN
cd $OUT/raw; for f in cuda_*.dump vulkan_*.dump; do c=cpu_$(basename $f .dump | sed -E 's/^[a-z]+_[a-z0-9]+_//')
 paste -d' ' $c.dump $f | awk -v n=${f%.dump} '$1!="pool"{d=$1-$2;if(d<0)d=-d;if(d>m)m=d;if($1!=$2)k++;t++}END{printf "%s: %d of %d differ, largest gap %.3e\n",n,k,t,m}'; done | tee $OUT/gaps.txt
gzip -f *.dump; echo RUN-DONE
