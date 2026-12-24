while pgrep -x bench_rank >/dev/null || pgrep -f examples/gpu3_cubecl_bench >/dev/null || ! [ -e /root/ab2.done ]; do sleep 3; done
rm -f /root/out/raw/bench_*.txt
bash /root/theta/scripts/gpu-cloud/gpu3way_session.sh setup
bash /root/theta/scripts/gpu-cloud/gpu3way_session.sh tests
bash /root/theta/scripts/gpu-cloud/gpu3way_session.sh timings
echo JOB-DONE
