#!/bin/bash
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/tgt; . /root/.cargo/env; cd /opt/theta
while pgrep -f /root/verify2.sh >/dev/null; do sleep 3; done
cargo test --profile fast-test --locked -p theta-api --test spike_guard --test device -- --nocapture > /root/out/warn.txt 2>&1; echo "STEP warn exit $?" > /root/out/verify3.log
# the bug put back (the compiler's own suggestion): the new test must fail
cp crates/theta-study/src/spots.rs /tmp/spots.rs
sed -i 's/let device_warning = spot.device.lock_note/let warning = spot.device.lock_note/; s/= device_warning.as_ref().filter/= warning.as_ref().filter/; s/run\["accuracy_warning"\] = w;/run["accuracy_warning"] = json!(w);/' crates/theta-study/src/spots.rs
cargo test --profile fast-test --locked -p theta-api --test spike_guard a_device_message > /root/out/mutant.txt 2>&1; echo "STEP mutant exit $? (want non-zero)" >> /root/out/verify3.log
cp /tmp/spots.rs crates/theta-study/src/spots.rs; echo ALL-DONE >> /root/out/verify3.log
