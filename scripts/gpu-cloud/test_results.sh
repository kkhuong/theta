#!/bin/bash
# Tests runpod.sh's results rules without a pod, a key or the network: curl and ssh are stubs (the "pod" is a local
# folder), the launcher runs from a copy in a temporary checkout with its own HOME and a made-up key.
#   scripts/gpu-cloud/test_results.sh
set -uo pipefail
SRC=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d); trap 'pkill -f "$T/theta/scripts" 2>/dev/null; rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/home/.runpod" "$T/theta/scripts/gpu-cloud" "$T/theta/results/gpu_cloud" "$T/state"
cp "$SRC"/*.sh "$SRC"/gpu_probe.c "$T/theta/scripts/gpu-cloud/"
echo not-a-key > "$T/home/.runpod/key"
G="$T/theta/results/gpu_cloud"; FAILS=0
export STATE="$T/state" THETA_MACHINE_FILE="$T/state/machine"

cat > "$T/bin/curl" <<'STUB'
#!/bin/bash
# Runpod's API: state/gone = terminated, state/log = the container's log.
out=/dev/stdout; method=GET; url=""
while [ $# -gt 0 ]; do case $1 in -o) out=$2; shift ;; -X) method=$2; shift ;; -w|-m|-K|-H|--data-binary) shift ;; http*) url=$1 ;; esac; shift; done
code=200; body='{}'
case "$method $url" in
  *"/logs?"*) sed 's/.*/data: {"line":"&"}/' "$STATE/log" 2>/dev/null; exit 0 ;;
  "DELETE "*) if [ -f "$STATE/refuse" ]; then code=500; elif [ -f "$STATE/gone" ]; then code=404; else touch "$STATE/gone"; fi ;;
  *"/catalog/gpus"*) body='{"gpus":[{"id":"NVIDIA L4","secure":true,"price":{"secure":0.5}}]}' ;;
  "POST "*graphql*) body='{"data":{"myself":{"clientBalance":29}}}' ;;
  "POST "*) code=500 ;;
  *"/billing/"*) ;;
  *"/pods/"*) if [ -f "$STATE/gone" ]; then code=404; elif [ -f "$STATE/ssh" ]; then body='{"status":"RUNNING","ssh":{"direct":{"port":1,"host":"pod"}}}'; else body='{"status":"RUNNING"}'; fi ;;
esac
echo "$body" > "$out"; printf '%s' "$code"
STUB
cat > "$T/bin/ssh" <<'STUB'
#!/bin/bash
[ -f "$STATE/sshdown" ] && exit 255
while [ $# -gt 0 ]; do case $1 in -o|-p) shift 2 ;; root@*) shift ;; *) break ;; esac; done # options may follow the host
# state/corrupt: the copy is damaged on its way
case "$*" in *"tar "*) if [ -f "$STATE/corrupt" ]; then d=$(mktemp -d); eval "$(echo "$*" | sed 's/&&.*//')" && cp -R . "$d" && cd "$d" && echo x >> "$(find . -type f | head -1)"; bash -c "find . -type f -print0 | tar --null -czf - -T -"; exit; fi ;; esac
exec bash -c "$*"
STUB
command -v sha256sum >/dev/null || printf '#!/bin/bash\nexec shasum -a 256 "$@"\n' > "$T/bin/sha256sum"
chmod +x "$T/bin/"*
export PATH="$T/bin:$PATH" HOME="$T/home" THETA_PULL_RETRY=0
R="$T/theta/scripts/gpu-cloud/runpod.sh"

ok() { if [ "$1" = 0 ]; then echo "ok    $2"; else echo "FAIL  $2"; FAILS=$((FAILS + 1)); sed 's/^/      /' "$T/out"; fi; }
fresh() { # mode private
  rm -rf "$STATE" "$T/pod" "$G"/pods "$G"/.private "$G"/.pod-* "$G"/.sync-*; mkdir -p "$STATE" "$T/pod/raw"
  [ "$1" = ssh ] && touch "$STATE/ssh"
  printf 'p1\tCARD\tsecure\t0.89\t60\tabc123\t%s\t%s\t%s\t%s\n' "$(date -u +%s)" "$1" "$T/pod" "${2:-0}" > "$G/.pod-p1"
}
gone() { [ -f "$STATE/gone" ]; }

fresh ssh; echo '{"ms":1}' > "$T/pod/raw/runs.jsonl"; echo 4090 > "$T/pod/machine file.txt"
"$R" terminate p1 > "$T/out" 2>&1; rc=$?
[ $rc = 0 ] && gone && cmp -s "$T/pod/raw/runs.jsonl" "$G/pods/p1/raw/runs.jsonl" && [ -f "$G/pods/p1/machine file.txt" ] && grep -q runs.jsonl "$G/pods/p1/SHA256SUMS" && grep -q abc123 "$G/pods/p1/POD.txt" && grep -q p1 "$G/ledger.tsv"; ok $? "terminate copies, verifies, then terminates and books the cost"

fresh ssh; echo a > "$T/pod/a"; touch "$STATE/sshdown"
"$R" terminate p1 > "$T/out" 2>&1; rc=$?; [ $rc != 0 ] && ! gone && [ -f "$G/.pod-p1" ]; ok $? "terminate refuses when the pod cannot be reached"
"$R" terminate p1 --reason watchdog > "$T/out" 2>&1; gone; ok $? "the watchdog terminates it anyway"

fresh ssh; echo a > "$T/pod/a"; touch "$STATE/corrupt"
"$R" terminate p1 > "$T/out" 2>&1; rc=$?; [ $rc != 0 ] && ! gone; ok $? "terminate refuses a copy that does not match the pod's checksums"

fresh ssh; "$R" terminate p1 > "$T/out" 2>&1; rc=$?; [ $rc != 0 ] && ! gone; ok $? "terminate refuses an empty results folder"
"$R" terminate p1 --discard-results > "$T/out" 2>&1; gone; ok $? "--discard-results terminates it"

fresh ssh; echo first > "$T/pod/raw/r"; printf 'l1\n' > "$T/pod/log"; echo x > "$T/pod/deleted"
"$R" fetch p1 > "$T/out" 2>&1; echo other > "$T/pod/raw/r"; printf 'l2\n' >> "$T/pod/log"; rm "$T/pod/deleted"
"$R" fetch p1 >> "$T/out" 2>&1; echo third > "$T/pod/raw/r"; "$R" fetch p1 >> "$T/out" 2>&1
D="$G/pods/p1"; [ "$(cat "$D/raw/r" "$D/raw/r.1.old" "$D/raw/r.2.old" | tr '\n' ' ')" = "third first other " ] && [ -f "$D/deleted" ] && [ ! -e "$D/log.1.old" ] && [ "$(wc -l < "$D/log" | tr -d ' ')" = 2 ]; ok $? "overwritten and deleted files keep their older copies; growing logs do not pile up"

fresh ssh; echo early > "$T/pod/a"
THETA_SYNC_SECS=1 "$R" sync-loop p1 > "$T/out" 2>&1 & L=$!
sleep 4; [ "$(cat "$G/pods/p1/a" 2>/dev/null)" = early ]; ok $? "the interval copy runs while the pod works"
rm "$G/.pod-p1"; sleep 3; ! kill -0 $L 2>/dev/null; ok $? "the interval copy ends with the pod's record"

fresh ssh 1; echo lib > "$T/pod/a"; "$R" terminate p1 > "$T/out" 2>&1; gone && [ -f "$G/.private/p1/a" ] && [ ! -e "$G/pods/p1" ]; ok $? "--private results go to the git-ignored folder"

fresh ssh; echo a > "$T/pod/a"
printf '#!/bin/bash\necho rustc 9.9.9\n' > "$T/rustc"; chmod +x "$T/rustc"
P="$G/pods/p1/pod_machine.txt"; "$R" fetch p1 > "$T/out" 2>&1; cp "$P" "$T/first" 2>/dev/null; rm -f "$T/pod/pod_machine.txt"
mv "$T/rustc" "$T/bin/rustc"; "$R" fetch p1 >> "$T/out" 2>&1; rm "$T/bin/rustc"
grep -q '^cpu_model: ' "$T/first" && grep -q '^cpu_threads: ' "$P" && grep -q '^gpu: ' "$P" && grep -q '^commit: ' "$P" && grep -q '^rustc' "$P" && [ ! -e "$P.1.old" ]; ok $? "the machine record comes with every copy, survives a cleared folder and gains the compiler"

mkdir -p "$HOME/.ssh"; echo "ssh-ed25519 AAAA" > "$HOME/.ssh/id_ed25519.pub"
THETA_GPU_DEPOSITED=30 "$R" launch --ssh --commit "$(printf "a%.0s" $(seq 40))" --results "$T/other" --dry-run --yes > "$T/out" 2>&1
# The pod's own command, taken from the request: it parses, and its machine step runs (its /root paths moved here).
sed -n '/"cmd": \[/{n;p;}' "$T/out" | jq -r . > "$T/cmd"
grep -o 'echo [A-Za-z0-9+/=]* | base64 -d > /root/machine_info.sh; bash /root/machine_info.sh .* | sed s/^/THETA-MACHINE:/;' "$T/cmd" | sed "s#/root/machine_info.sh#$T/mi.sh#g; s#/THETA-MACHINE:/#'/THETA-MACHINE:/'#" > "$T/step"
rm -f "$THETA_MACHINE_FILE"; mkdir -p "$STATE"; grep -q THETA_LAUNCHED_FROM "$T/out" && bash -n "$T/cmd" && bash "$T/step" > "$T/boot" 2>&1 && grep -q '^THETA-MACHINE:cpu_model' "$T/boot" && [ -s "$T/other/pod_machine.txt" ]; ok $? "a launch records the machine in the results folder before any job"

fresh script; echo "just a log" > "$STATE/log"
"$R" terminate p1 > "$T/out" 2>&1; rc=$?; [ $rc != 0 ] && ! gone && grep -q "just a log" "$G/pods/p1/pod.log"; ok $? "a script pod without a results block is refused, its log kept"
mkdir -p "$T/b/gpu_cloud_x"; echo s > "$T/b/gpu_cloud_x/summary.txt"; tar -C "$T/b" -czf "$T/b/gpu_cloud_x.tgz" gpu_cloud_x
{ echo "=====THETA-RESULTS-BEGIN gpu_cloud_x.tgz sha256=$(sha256sum "$T/b/gpu_cloud_x.tgz" | cut -d' ' -f1)====="; base64 < "$T/b/gpu_cloud_x.tgz"; echo "=====THETA-RESULTS-END====="; } > "$STATE/log"
"$R" terminate p1 > "$T/out" 2>&1; gone && [ -f "$T/theta/results/gpu_cloud_x/summary.txt" ]; ok $? "a script pod with a verified results block is terminated"

fresh script; touch "$STATE/gone"
"$R" terminate p1 > "$T/out" 2>&1; rc=$?; [ $rc = 0 ] && grep -q "already gone" "$T/out" && ! grep -q "could not terminate" "$T/out" && [ ! -e "$G/.pod-p1" ]; ok $? "a pod that is already gone is no failure, and its cost is booked"
fresh script; touch "$STATE/refuse"
"$R" terminate p1 --discard-results > "$T/out" 2>&1; rc=$?; [ $rc != 0 ] && grep -q "could not terminate p1" "$T/out" && grep -q "HTTP 500" "$T/out" && [ -f "$G/.pod-p1" ]; ok $? "a pod that Runpod does not terminate is a loud failure"

# --code from a commit the mirror has: no patch when HEAD is that commit, one that applies when HEAD has more.
printf '#!/bin/bash\nexit 0\n' > "$T/theta/scripts/secret-scan.sh"; chmod +x "$T/theta/scripts/secret-scan.sh"
g() { git -C "$T" -c user.name=t -c user.email=t@example.invalid "$@"; }
g init -q; echo one > "$T/theta/file"; g add theta/file; g commit -qm one; C=$(g rev-parse HEAD); M=$(printf 'a%.0s' $(seq 40))
code() { THETA_CODE_MIRROR_PAIR=$C:$M THETA_GPU_DEPOSITED=30 "$R" launch --code --script scripts/gpu-cloud/setup_check.sh --gpu "NVIDIA L4" --cloud secure --minutes 10 --dry-run --yes > "$T/out" 2>&1; }
code; grep -q "$M" "$T/out" && grep -q "no patch" "$T/out" && ! grep -q '"THETA_PATCH_B64"' "$T/out"; ok $? "--code sends no patch when HEAD is the mirrored commit"
printf 'one\ntwo' > "$T/theta/file"; g commit -qam two; code
g checkout -q "$C"; sed -n 's/.*"THETA_PATCH_B64": "\([^"]*\)".*/\1/p' "$T/out" | base64 -d | gunzip | (cd "$T/theta" && git apply --directory=theta 2>> "$T/out"); [ "$(cat "$T/theta/file")" = "$(printf 'one\ntwo')" ]; ok $? "--code sends a patch that applies when HEAD has more"

echo; [ "$FAILS" = 0 ] && echo "all passed" || { echo "$FAILS failed"; exit 1; }
