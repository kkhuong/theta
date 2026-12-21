cd /root
while pgrep -x cargo >/dev/null || pgrep -f 'theta_postflop-' >/dev/null; do sleep 2; done
tail -1 b.log; uptime
N=/root/theta-target/release/examples/gpu3_cubecl_bench
export THETA_CUBECL_RUNTIME=cuda CPU=0
for c in river turn; do for tg in 128,128,64 256,128,64 512,128,64 1024,128,64; do for rep in 1 2; do
for v in "base /root/bench_base 0" "base /root/bench_base 1" "rank $N 0"; do set -- $v
echo "$c tg $tg $1 unchecked $3: $(THETA_CUBECL_UNCHECKED=$3 TG=$tg $2 $c 60 2>&1 | grep -o '[0-9.]* s per iter')"; done; done; done; done
