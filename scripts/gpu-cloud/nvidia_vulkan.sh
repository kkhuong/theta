#!/usr/bin/env bash
# Make the NVIDIA Vulkan driver work inside a GPU container whose runtime mounts only the compute and utility parts
# of the host's driver (Runpod, 2026-12-19: NVIDIA_DRIVER_CAPABILITIES=all set, but libGLX_nvidia.so.0 not mounted,
# so wgpu found no adapter; results/gpu_cloud_2026-12-19_nvidia_l4_phase0). The kernel module is the host's; only
# the user-space graphics libraries of the SAME driver version are added, from NVIDIA's own installer (.run, extracted,
# never run: no kernel module, nothing replaced), then the Vulkan ICD file, then vulkaninfo must show the NVIDIA GPU.
#
#   nvidia_vulkan.sh OUTDIR                 diagnose, install, verify; exit 0 when Vulkan sees the NVIDIA GPU, 1 if not
#   nvidia_vulkan.sh --extract-only OUTDIR  download, extract and install the libraries and the ICD, no verification
#                                           (CI checks the steps on a machine without an NVIDIA GPU)
#
# THETA_NVIDIA_VERSION overrides the driver version (else /proc/driver/nvidia/version, else nvidia-smi).
# Writes OUTDIR/vulkan_diag.txt (what the container had before), OUTDIR/vulkan_setup.txt (what was done) and
# OUTDIR/vulkaninfo.txt. Runs as root (a container's default).
set -uo pipefail

EXTRACT_ONLY=0
[ "${1:-}" = --extract-only ] && { EXTRACT_ONLY=1; shift; }
OUT=${1:-/tmp/nvidia_vulkan}
mkdir -p "$OUT"
LIBDIR=/usr/lib/x86_64-linux-gnu
LOG="$OUT/vulkan_setup.txt"
: > "$LOG"
say() { echo "[vulkan] $*" | tee -a "$LOG"; }

export DEBIAN_FRONTEND=noninteractive
command -v curl >/dev/null && command -v vulkaninfo >/dev/null && [ -e "$LIBDIR/libGLdispatch.so.0" ] || {
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends curl ca-certificates libvulkan1 vulkan-tools libglvnd0 libx11-6 \
    libxext6 libegl1 pciutils >/dev/null
}

# 1. What the container has (before any change).
{
  echo "NVIDIA_DRIVER_CAPABILITIES=${NVIDIA_DRIVER_CAPABILITIES:-unset}"
  echo "NVIDIA_VISIBLE_DEVICES=${NVIDIA_VISIBLE_DEVICES:-unset}"
  echo "--- /proc/driver/nvidia/version"; cat /proc/driver/nvidia/version 2>&1
  echo "--- /dev"; ls -l /dev/nvidia* /dev/dri 2>&1
  echo "--- $LIBDIR/*nvidia*"; ls -l "$LIBDIR"/*nvidia* 2>&1
  echo "--- ldconfig -p | grep -i nvidia"; ldconfig -p 2>&1 | grep -i nvidia
  echo "--- ICD files"; ls -l /etc/vulkan/icd.d /usr/share/vulkan/icd.d 2>&1
  echo "--- mounts with nvidia"; grep -i nvidia /proc/mounts 2>&1 | head -40
} > "$OUT/vulkan_diag.txt" 2>&1
sed 's/^/[vulkan diag] /' "$OUT/vulkan_diag.txt" | head -80

# 2. The host driver's version.
V=${THETA_NVIDIA_VERSION:-}
[ -n "$V" ] || V=$(grep -oE '[0-9]{3}\.[0-9]+(\.[0-9]+)?' /proc/driver/nvidia/version 2>/dev/null | head -1)
[ -n "$V" ] || V=$(nvidia-smi --query-gpu=driver_version --format=csv,noheader 2>/dev/null | head -1 | tr -d ' ')
[ -n "$V" ] || { say "no NVIDIA driver version (no /proc/driver/nvidia/version, no nvidia-smi)"; exit 1; }
say "host driver $V"

# 3. The graphics libraries of that version, when the runtime did not mount them.
if [ -e "$LIBDIR/libGLX_nvidia.so.$V" ] && [ -e "$LIBDIR/libnvidia-glvkspirv.so.$V" ] && [ "$EXTRACT_ONLY" = 0 ]; then
  say "libGLX_nvidia.so.$V and libnvidia-glvkspirv.so.$V are mounted already"
  EXT=""
else
  run=/tmp/NVIDIA-Linux-x86_64-$V.run
  if [ ! -s "$run" ]; then
    # NVIDIA's servers sometimes answer 403 to a CI runner for files that exist (2026-12-21); curl's --retry does not
    # retry a 403, so three rounds over the mirrors.
    for wait in 0 20 60; do
      sleep "$wait"
      for u in "https://us.download.nvidia.com/tesla/$V/NVIDIA-Linux-x86_64-$V.run" \
               "https://download.nvidia.com/XFree86/Linux-x86_64/$V/NVIDIA-Linux-x86_64-$V.run"; do
        say "download $u"
        curl -fsSL --retry 3 -m 300 -o "$run" "$u" && break 2
        rm -f "$run"
      done
    done
  fi
  [ -s "$run" ] || { say "could not download NVIDIA's installer for $V"; exit 1; }
  rm -rf "/tmp/NVIDIA-Linux-x86_64-$V"
  (cd /tmp && sh "$run" -x > /dev/null) || { say "could not extract $run"; exit 1; }
  EXT=/tmp/NVIDIA-Linux-x86_64-$V
  n=0
  # Every 64-bit user-space library of that version the container lacks (cp -n: what the runtime mounted stays).
  for f in "$EXT"/lib*.so."$V"; do
    b=$(basename "$f")
    # Only NVIDIA's own driver libraries: the installer also carries glvnd's libEGL / libGL / libGLX / libGLdispatch,
    # which would shadow the system's (libglvnd0, installed above).
    case $b in *nvidia*) ;; *) continue ;; esac
    case $b in libnvidia-gtk*|libnvidia-wayland-client*) continue ;; esac
    [ -e "$LIBDIR/$b" ] && continue
    cp -n "$f" "$LIBDIR/$b" && n=$((n + 1)) && echo "  added $b" >> "$LOG"
  done
  ldconfig
  say "added $n libraries of driver $V from NVIDIA's installer (not run; no kernel module)"
fi

# 4. The ICD file (the installer's template, else the standard one).
mkdir -p /usr/share/vulkan/icd.d /etc/vulkan/icd.d
if [ -n "${EXT:-}" ] && [ -f "$EXT/nvidia_icd.json.template" ]; then
  sed 's/__NV_VK_ICD__/libGLX_nvidia.so.0/' "$EXT/nvidia_icd.json.template" > /usr/share/vulkan/icd.d/nvidia_icd.json
elif [ -n "${EXT:-}" ] && [ -f "$EXT/nvidia_icd.json" ]; then
  sed 's/__NV_VK_ICD__/libGLX_nvidia.so.0/' "$EXT/nvidia_icd.json" > /usr/share/vulkan/icd.d/nvidia_icd.json
elif ! [ -f /usr/share/vulkan/icd.d/nvidia_icd.json ] && ! [ -f /etc/vulkan/icd.d/nvidia_icd.json ]; then
  printf '{ "file_format_version": "1.0.0", "ICD": { "library_path": "libGLX_nvidia.so.0", "api_version": "1.3.0" } }\n' \
    > /usr/share/vulkan/icd.d/nvidia_icd.json
fi
say "ICD: $(cat /usr/share/vulkan/icd.d/nvidia_icd.json /etc/vulkan/icd.d/nvidia_icd.json 2>/dev/null | tr -d '\n' | tr -s ' ' | cut -c1-200)"
rm -f /tmp/NVIDIA-Linux-x86_64-"$V".run
rm -rf /tmp/NVIDIA-Linux-x86_64-"$V"

if [ "$EXTRACT_ONLY" = 1 ]; then
  [ -e "$LIBDIR/libGLX_nvidia.so.$V" ] && [ -e "$LIBDIR/libGLX_nvidia.so.0" ] || { say "libGLX_nvidia.so.0 missing after the install"; exit 1; }
  say "extract-only: libraries and ICD in place"
  exit 0
fi

# 5. Verify: Vulkan must list the NVIDIA GPU (not just Mesa's llvmpipe).
VK_LOADER_DEBUG=error vulkaninfo --summary > "$OUT/vulkaninfo.txt" 2>&1
grep -E 'deviceName|driverName|driverInfo|apiVersion|deviceType' "$OUT/vulkaninfo.txt" | sed 's/^/[vulkan] /'
if grep -qiE 'driverName *= *NVIDIA|deviceName *= *NVIDIA' "$OUT/vulkaninfo.txt"; then
  say "OK: Vulkan sees the NVIDIA GPU"
  exit 0
fi
say "FAILED: Vulkan does not see the NVIDIA GPU"
{ echo "--- ldd libGLX_nvidia.so.0"; ldd "$LIBDIR/libGLX_nvidia.so.0" 2>&1; echo "--- vulkaninfo (head)"; head -40 "$OUT/vulkaninfo.txt"; } | tee -a "$LOG"
exit 1
