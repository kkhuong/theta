#!/bin/bash
# proto.sh THETA_DIR [processor]: builds the trial kernel beside Theta's own lane kernels and times both on one core (CORE, default 3).
H=$(cd "$(dirname "$0")" && pwd); W=$1/crates/theta-postflop/src; O=${OUT:-$(mktemp -d)}; cp "$H/proto.rs" "$W/simd.rs" "$O/"
sed -n '/^+++ b.*trial.rs/,/^diff/p' "$H/trial.patch" | grep '^+' | sed '1d;s/^+//' > "$O/trial.rs"
grep -v '^//!' "$W/multiway/lanes.rs" | sed 's/pub(super)/pub(crate)/' > "$O/lanes_body.rs"
{ echo 'pub const SNAP: f64 = 1e-12;'; echo '#[derive(Clone, Copy)]'; sed -n '/^pub struct SemiWeights/,/^}/p;/^impl SemiWeights/,/^}/p;/^pub fn combo_table/,/^}/p;/^pub fn combo_cards_table/,/^}/p' "$W/multiway/showdown.rs"; } > "$O/stub.rs"
cd "$O" && rustc --edition 2021 -A warnings -C opt-level=3 -C codegen-units=1 -C target-cpu="${2:-native}" -C target-feature=+prefer-no-gather,+prefer-no-scatter proto.rs -o proto && taskset -c "${CORE:-3}" ./proto
