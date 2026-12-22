#!/bin/bash
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/tgt; . /root/.cargo/env; cd /opt/theta; exec > /root/out/verify2.log 2>&1
F="--profile fast-test --locked"
step() { local n=$1; shift; "$@" > /root/out/$n.txt 2>&1; echo "STEP $n exit $?"; grep -E "^test result|^error|^test .*FAILED|panicked" /root/out/$n.txt | head -14; }
step golden cargo test $F -p theta-api -p theta-cli --no-fail-fast --test reference --test golden_api --test golden_cli
step study cargo test $F -p theta-study --no-fail-fast
step study_cubecl_build cargo test $F -p theta-study --features gpu-cubecl --no-run
step api_cubecl_build cargo test $F -p theta-api --features gpu-cubecl --no-run
step release cargo build --release --locked
export CARGO_TARGET_DIR=/root/tgt; ln -sfn /root/tgt target
step docs scripts/check-docs.sh
tail -5 /root/out/docs.txt
echo ALL-DONE
