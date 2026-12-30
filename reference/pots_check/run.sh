#!/usr/bin/env bash
# Checks Theta's answers in pots of 3 and more: run.sh FROM TO [kinds, default "river turn"]
# One line a spot: kind, seed, ok or BAD, differences. BAD spots keep their call and answers in $OUT.
# THETA=path of theta (default ../../target/release/theta), OUT=folder of the results (default ./out), JOBS=spots at once.
set -u
here=$(cd "$(dirname "$0")" && pwd); from=${1:?from seed}; to=${2:?to seed}; kinds=${3:-river turn}
export THETA=${THETA:-$here/../../target/release/theta} OUT=${OUT:-$here/out} PC=${PC:-$here/target/release/pots_check}
export THETA_TUNE=off THETA_CACHE=off
[ -x "$PC" ] && [ -n "${NOBUILD:-}" ] || (cd "$here" && cargo build --release -q) || exit 1
mkdir -p "$OUT"; THETA_DATA_DIR=$(mktemp -d); export THETA_DATA_DIR
one() {
  kind=$1 seed=$2; w=$(mktemp -d); "$PC" gen "$kind" "$seed" > "$w/spot.json"
  if [ "$kind" = pre ] || [ "$kind" = short ] || [ "$kind" = nine ]; then
    sed 's/^{"tag":"[^"]*",/{/' "$w/spot.json" > "$w/call.json"; "$THETA" --json call nash @"$w/call.json" > "$w/a0.json" 2> "$w/err" ; line=$("$PC" checkpre "$w/spot.json" "$w/a0.json" $(case "$kind" in (short) echo 800000 ;; (nine) echo 320000 ;; esac) 2>&1)
  else
    # always saved and opened again: the second half of the answer comes from the file. The tag is this program's own.
    ante=',"ante":0'; case "$(sed 's/.*"board"//' "$w/spot.json")" in *'"ante"'*) ante= ;; esac
    sed "s/^{.tag.*.board.:/{\"board\":/; s#}\$#$ante,\"save\":\"$w/s.theta\"}#" "$w/spot.json" > "$w/call.json"
    "$THETA" --json call postflop_solve_multiway @"$w/call.json" > "$w/a0.json" 2> "$w/err"; i=0
    [ -s "$w/a0.json" ] || i=40
    while [ $i -lt 40 ]; do
      m=$("$PC" missing "$w/spot.json" "$w"/a?.json $(ls "$w"/a??.json 2>/dev/null) 2>/dev/null) || break
      [ "$m" = "[]" ] && [ $i -gt 0 ] && break; i=$((i + 1))
      printf '{"file":"%s","detail_depth":1,"hand_evs":true,"lines":%s}' "$w/s.theta" "$m" > "$w/open.json"
      "$THETA" --json call postflop_load_multiway @"$w/open.json" > "$w/a$i.json" 2>> "$w/err"
    done
    line=$("$PC" check "$w/spot.json" "$w"/a?.json $(ls "$w"/a??.json 2>/dev/null) 2>&1)
  fi
  echo "$kind $seed ${line:-no answer: $(head -c 300 "$w/err")}"
  case "$line" in ok*) ;; *) rm -rf "$OUT/$kind-$seed"; cp -r "$w" "$OUT/$kind-$seed" ;; esac
  rm -rf "$w"
}
export -f one
for k in $kinds; do for s in $(seq "$from" "$to"); do echo "$k $s"; done; done | xargs -P "${JOBS:-2}" -L 1 bash -c 'one $0 $1' | tee -a "$OUT/log.txt"
rm -rf "$THETA_DATA_DIR"
