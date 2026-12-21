export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/tgt; . /root/.cargo/env; cd /opt/theta
T="cargo test --profile fast-test --locked -p theta-api --test spike_guard"
S=crates/theta-study/src/spots.rs
sha256sum $S crates/theta-api/tests/spike_guard.rs
$T -- --nocapture > /root/out/warn2.txt 2>&1; echo "fixed: exit $?"; grep -E "^test |GPU here|test result|panicked" /root/out/warn2.txt
cp $S /tmp/spots.rs
sed -i 's/let device_warning = spot.device.lock_note/let warning = spot.device.lock_note/; s/= device_warning.as_ref().filter/= warning.as_ref().filter/; s/run\["accuracy_warning"\] = w;/run["accuracy_warning"] = json!(w);/' $S
$T a_device_message > /root/out/mutant.txt 2>&1; echo "bug put back: exit $? (want non-zero)"; grep -E "^test |panicked|^error\[" -A2 /root/out/mutant.txt | cut -c1-200
cp /tmp/spots.rs $S
