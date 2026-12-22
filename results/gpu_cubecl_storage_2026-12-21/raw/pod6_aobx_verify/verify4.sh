export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/tgt; . /root/.cargo/env; cd /opt/theta
while pgrep -f /root/verify3.sh >/dev/null; do sleep 3; done
cargo test --profile fast-test --locked -p theta-api -p theta-cli --no-fail-fast --test reference --test golden_api --test golden_cli > /root/out/golden2.txt 2>&1; echo "STEP golden2 exit $?" > /root/out/verify4.log
sha256sum crates/theta-study/src/spots.rs crates/theta-api/tests/spike_guard.rs crates/theta-cli/tests/golden/ops_json.txt >> /root/out/verify4.log; echo ALL-DONE >> /root/out/verify4.log
