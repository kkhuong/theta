#!/bin/bash
# Build and test theta on Linux in Docker (the official rust image), from a copy of this tree, so a Mac
# can check the Linux build without a Linux machine.
#
#   scripts/linux-test.sh                 native arch of the Docker VM (arm64 on Apple silicon)
#   scripts/linux-test.sh --amd64         x86_64 under emulation (slow: about 5-10x)
#   THETA_DOCKER_CPUS=4 THETA_DOCKER_MEM=4g scripts/linux-test.sh
#   THETA_COMPAT=hrc scripts/linux-test.sh   passed into the container (.cargo/config.toml sets it for cargo too)
# The Docker VM takes about 5 GB of the Mac's memory while it runs: not alongside other big builds.
#
# The source is copied into the container (tests write files next to fixtures, and nothing must land in
# this tree). The cargo registry and the target dir live in named Docker volumes, so a second run is
# incremental. Output: the full cargo log on stdout; the last lines are the test totals.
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
IMAGE="${THETA_DOCKER_IMAGE:-rust:1}"
# The workspace's release profile is fat LTO with one codegen unit; THETA_LTO=thin makes iteration cheaper.
LTO="${THETA_LTO:-fat}"
EXCLUDE="${THETA_TEST_EXCLUDE:---exclude theta-check}"

# Only what the build and the tests read: no target dirs, no vendor clones, no results.
COPYFILE_DISABLE=1 tar -C "$ROOT" --no-xattrs -cf - --exclude='target' --exclude='target-*' --exclude='.DS_Store' \
    Cargo.toml Cargo.lock version.txt release.json LICENSE crates fixtures tools docs scripts \
    $( [ -d "$ROOT/re" ] && echo re ) $( [ -d "$ROOT/.cargo" ] && echo .cargo ) $( [ -d "$ROOT/.githooks" ] && echo .githooks ) |
docker run --rm -i $PLATFORM ${PATCH_MOUNT[@]+"${PATCH_MOUNT[@]}"} --cpus="$CPUS" --memory="$MEM" \
    -v "theta-cargo-registry-$TAG:/usr/local/cargo/registry" \
    -v "theta-cargo-git-$TAG:/usr/local/cargo/git" \
    -v "theta-target-$TAG:/target" \
    -e CARGO_TARGET_DIR=/target -e CARGO_BUILD_JOBS="$CPUS" -e CARGO_PROFILE_RELEASE_LTO="$LTO" \
    -e RUST_TEST_THREADS="$CPUS" -e THETA_TEST_EXCLUDE="$EXCLUDE" ${THETA_COMPAT:+-e THETA_COMPAT="$THETA_COMPAT"} \
    "$IMAGE" bash -c '
set -uo pipefail
mkdir -p /work && cd /work && tar -xf -
if [ -f /patch.diff ]; then patch -p1 < /patch.diff || exit 1; fi
echo "== $(uname -sm), $(nproc) cpus, $(rustc -V)"
cargo build --release --locked 2>&1 | tail -n 5 || exit 1
cargo test --release --locked --workspace $THETA_TEST_EXCLUDE --no-fail-fast 2>&1 | tee /tmp/test.log
status=${PIPESTATUS[0]}
echo "== totals"
awk "/^test result:/ { for (i = 1; i <= NF; i++) { if (\$(i+1) ~ /^passed/) p += \$i; if (\$(i+1) ~ /^failed/) f += \$i; if (\$(i+1) ~ /^ignored/) g += \$i } }
     END { printf \"passed %d, failed %d, ignored %d\n\", p, f, g }" /tmp/test.log
grep -E "^test .* FAILED$|^error: test failed" /tmp/test.log || true
exit $status
'
