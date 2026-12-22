#!/bin/bash
# Default memory limit and the storage `auto` picks, per build, at one moment (no memory_mb, no THETA_MEMORY_MB):
# postflop_solve estimate_only on the k72r, flop_small, flop_light and turn spots, plus vm_stat around it.
#   limits.sh LABEL=THETA_BIN ...
HERE=$(cd "$(dirname "$0")" && pwd)
unset THETA_MEMORY_MB
T=$(mktemp -d)
vm_stat | grep -E "Pages (free|speculative|inactive|purgeable)|File-backed|occupied by compressor|stored in compressor"; sysctl vm.swapusage
for lb in "$@"; do
  label=${lb%%=*}; bin=${lb#*=}
  for spot in k72r flop_small flop_light turn; do
    snake - "$HERE/spots.json" "$spot" "$T/req.json" <<'PY'
import json, sys
r = dict(json.load(open(sys.argv[1]))[sys.argv[2]])
r.update(estimate_only=True, cache=False)
json.dump(r, open(sys.argv[3], 'w'))
PY
    THETA_CACHE=off "$bin" --json call postflop_solve @"$T/req.json" 2>&1 | snake -c "
import json, sys
t = sys.stdin.read()
try:
    r = json.loads(t); e = r.get('estimate') or r['run']['estimate']
    print('$label', '$spot', 'available', round(e['available_memory'] / 1e9, 2), 'limit', round(e['memory_limit'] / 1e9, 2), 'auto', e['storage'], 'f32 MB', round(e['memory_bytes_full_tree'] / 1e6), sep='\t')
except Exception:
    print('$label', '$spot', 'ERROR', t[:200].replace(chr(10), ' '), sep='\t')"
  done
done
rm -rf "$T"
