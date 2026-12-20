#!/bin/bash
# The compact estimate (postflop_solve estimate_only, nothing built) of every spot, by part, for each build given:
#   estimates.sh LABEL=THETA_BIN [...]   ->  label spot memory_bytes rows metadata tables scratch base nodes
HERE=$(cd "$(dirname "$0")" && pwd)
for lb in "$@"; do
  label=${lb%%=*}; bin=${lb#*=}
  for spot in river turn flop_small flop_light flop_full; do
    TMP=$(mktemp -d)
    snake "$HERE/req.sn" "$spot" compact 1 "$TMP/req.json" '{"estimate_only": true}'
    THETA_CACHE=off THETA_TUNE=off "$bin" --json call postflop_solve @"$TMP/req.json" > "$TMP/out.json" 2>/dev/null
    snake - "$TMP/out.json" "$label" "$spot" <<'PY'
import json, sys
r = json.load(open(sys.argv[1])); r = r.get('result', r)
e = r.get('estimate') or r['run']['estimate']
p = e.get('memory_parts', {})
print('\t'.join(map(str, [sys.argv[2], sys.argv[3], e['memory_bytes']] + [p.get(k, '') for k in ('rows', 'metadata', 'tables', 'scratch', 'base')] + [e.get('nodes')])))
PY
    rm -rf "$TMP"
  done
done
