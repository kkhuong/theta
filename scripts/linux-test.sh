#!/bin/bash
# Build and test theta on Linux in Docker (the official rust image), from a copy of this tree, so a Mac
# can check the Linux build without a Linux machine.
#
#   scripts/linux-test.sh                 native arch of the Docker VM (arm64 on Apple silicon)
#   scripts/linux-test.sh --amd64         x86_64 under emulation (slow: about 5-10x; pulls an amd64 image)
#   THETA_DOCKER_CPUS=4 THETA_DOCKER_MEM=4g scripts/linux-test.sh
#   THETA_COMPAT=hrc scripts/linux-test.sh   passed into the container (.cargo/config.toml sets it for cargo too)
#   THETA_PROFILE=release scripts/linux-test.sh   the shipped profile (fat LTO, THETA_LTO=thin to shorten it);
#                                         default fast-test, the profile of the Mac's suite (debug assertions on)
#   THETA_TEST_FILTER='-p theta-api' scripts/linux-test.sh   only these packages (default: the workspace)
#   THETA_TEST_THREADS=2 scripts/linux-test.sh   test binaries run with 2 test threads (default: the CPUs), for less memory
# The Docker VM takes 5-8 GB of the Mac's memory while it runs (8.1 GB on 2026-12-18) and keeps it until Docker quits:
# not alongside other big builds; quit Docker Desktop afterwards.
#
# The source is copied into the container (tests write files next to fixtures, and nothing must land in
# this tree): every file git tracks under theta/ plus new files not ignored, i.e. what a CI checkout
# holds (2026-12-18: crates read results/ folders and programs.toml, which a fixed list missed). The
# cargo registry and the target dir live in named Docker volumes, so a second run is incremental
# (`docker volume rm theta-target-arm64` frees it). Output: the full cargo log on stdout; the last lines
# are the test totals and the failed tests.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PLATFORM=""
PATCH_MOUNT=()
# THETA_PATCH=file.diff: a patch (paths relative to theta/, -p1) applied to the copy only, e.g. to get past
# a build error in a crate someone else is editing.
if [ -n "${THETA_PATCH:-}" ]; then PATCH_MOUNT=(-v "$(cd "$(dirname "$THETA_PATCH")" && pwd)/$(basename "$THETA_PATCH"):/patch.diff:ro"); fi
TAG="arm64"
if [ "${1:-}" = "--amd64" ]; then PLATFORM="--platform=linux/amd64"; TAG="amd64"; shift; fi
CPUS="${THETA_DOCKER_CPUS:-4}"
MEM="${THETA_DOCKER_MEM:-4g}"
IMAGE="${THETA_DOCKER_IMAGE:-rust:1.101.0}"
# The workspace's release profile is fat LTO with one codegen unit; THETA_LTO=thin makes iteration cheaper.
LTO="${THETA_LTO:-fat}"
PROFILE="${THETA_PROFILE:-fast-test}"
EXCLUDE="${THETA_TEST_EXCLUDE:---exclude theta-check}"
FILTER="${THETA_TEST_FILTER:---workspace $EXCLUDE}"

# What a checkout holds: tracked files (as they are in this tree) and new files git does not ignore; no
# target dirs, no vendor clones (both ignored).
cd "$ROOT"
git ls-files -z --cached --others --exclude-standard . | while IFS= read -r -d '' f; do [ -e "$f" ] && printf '%s\0' "$f"; done |
COPYFILE_DISABLE=1 tar --no-xattrs --null -T - -cf - |
docker run --rm -i $PLATFORM ${PATCH_MOUNT[@]+"${PATCH_MOUNT[@]}"} --cpus="$CPUS" --memory="$MEM" \
    -v "theta-cargo-registry-$TAG:/usr/local/cargo/registry" \
    -v "theta-cargo-git-$TAG:/usr/local/cargo/git" \
    -v "theta-target-$TAG:/target" \
    -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS="$CPUS" -e CARGO_PROFILE_RELEASE_LTO="$LTO" \
    -e RUST_TEST_THREADS="${THETA_TEST_THREADS:-$CPUS}" -e THETA_PROFILE="$PROFILE" -e THETA_TEST_FILTER="$FILTER" \
    ${THETA_COMPAT:+-e THETA_COMPAT="$THETA_COMPAT"} \
    "$IMAGE" bash -c '
set -uo pipefail
mkdir -p /work && cd /work && tar -xf -
if [ -f /patch.diff ]; then patch -p1 < /patch.diff || exit 1; fi
echo "== $(uname -sm), $(nproc) cpus, $(rustc -V), profile $THETA_PROFILE"
if ! cargo build --profile "$THETA_PROFILE" --locked --workspace > /tmp/build.log 2>&1; then
  grep -E "^error" -A12 /tmp/build.log | head -80; tail -n 3 /tmp/build.log; exit 1
fi
tail -n 1 /tmp/build.log
cargo test --profile "$THETA_PROFILE" --locked $THETA_TEST_FILTER --no-fail-fast 2>&1 | tee /tmp/test.log
status=${PIPESTATUS[0]}
echo "== totals"
awk "/^test result:/ { for (i = 1; i <= NF; i++) { if (\$(i+1) ~ /^passed/) p += \$i; if (\$(i+1) ~ /^failed/) f += \$i; if (\$(i+1) ~ /^ignored/) g += \$i } }
     END { printf \"passed %d, failed %d, ignored %d\n\", p, f, g }" /tmp/test.log
grep -E "^test .* FAILED$|^error: test failed" /tmp/test.log || true
exit $status
'
