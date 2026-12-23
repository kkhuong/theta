cd /root
while pgrep -x cargo >/dev/null || pgrep -x bench_base >/dev/null; do sleep 2; done
tail -1 b.log
N=/root/theta-target/release/examples/gpu3_cubecl_bench
export THETA_CUBECL_RUNTIME=cuda CPU=0
for c in river turn; do for tg in 128,128,64 256,128,64 512,128,64; do for rep in 1 2; do
for v in "rank /root/bench_rank" "chunk $N"; do set -- $v
echo "$c tg $tg $1: $(TG=$tg $2 $c 60 2>&1 | grep -o '[0-9.]* s per iter')"; done; done; done; done
for c in river turn; do TG=256,128,64 PROFILE=1 $N $c 60 | grep -E 'profile|set-up'; done
echo AB2-DONE
