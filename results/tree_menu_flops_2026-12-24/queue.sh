#!/bin/bash
# Runs the jobs of a queue file in order, several at a time, within a thread and a memory budget; lines may be added while it runs.
#   queue.sh QUEUE OUT_DIR TREE_MENU SLOTS THREADS_PER_JOB MEM_GB     (a line: GB SPOT TREE ACCURACY MAX_ITERS [extra options])
# Ends 10 minutes after the queue is empty, or at once when OUT_DIR/stop exists and nothing runs.
Q=$1 O=$2 B=$3 SLOTS=$4 T=$5 MEM=$6; mkdir -p "$O"; n=0 idle=0
declare -A mem
while :; do
  used=0 running=0
  for p in "${!mem[@]}"; do if kill -0 "$p" 2>/dev/null; then used=$(awk "BEGIN{print $used+${mem[$p]}}"); running=$((running+1)); else unset "mem[$p]"; fi; done
  line=$(sed -n "$((n+1))p" "$Q")
  if [ -n "$line" ] && [ ! -e "$O/stop" ]; then
    idle=0; read -r gb spot tree acc max extra <<< "$line"
    if [ $running -lt "$SLOTS" ] && awk "BEGIN{exit !($used+$gb<=$MEM)}"; then
      n=$((n+1)); echo "$(date -u +%T) start $line" >> "$O/queue.log"
      # shellcheck disable=SC2086
      ( RAYON_NUM_THREADS=$T "$B" flop "$spot" "$O" --trees "$tree" --accuracy "$acc" --max-iters "$max" --every 20 $extra \
          > "$O/log_${n}_${spot/@/_}_${tree//[\/:]/_}.txt" 2>&1; echo "$(date -u +%T) exit $? $line" >> "$O/queue.log" ) &
      mem[$!]=$gb
      continue
    fi
  elif [ $running = 0 ]; then
    idle=$((idle+1)); { [ $idle -gt 120 ] || [ -e "$O/stop" ]; } && break
  fi
  sleep 5
done
echo "$(date -u +%T) queue done" >> "$O/queue.log"
