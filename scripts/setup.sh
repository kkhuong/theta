#!/bin/sh
# One-command setup for theta on macOS, Linux and FreeBSD (Windows: scripts/setup.ps1): finds the system, the CPU and
# the GPUs, installs what is missing (Rust; on Linux the GPU's user-space Vulkan driver), picks the cargo features,
# builds, checks that a solve really runs on the GPU, and prints a one-screen summary.
#
#   scripts/setup.sh                 detect, ask before each install, build, verify
#   scripts/setup.sh --dry-run       print what it would do, change nothing (no installs, no build)
#   scripts/setup.sh --yes           no questions: every install is accepted (CI, containers, rented GPU pods)
#   scripts/setup.sh --deps-only     the GPU's Vulkan driver and its check only: no Rust, no build (pods that build
#                                    on their own: scripts/gpu-cloud). Exit 0 when Vulkan sees the GPU.
#   scripts/setup.sh --gpu           build the GPU path even without a GPU found (a software adapter such as Mesa
#                                    lavapipe: CI); --cpu builds without it and installs no GPU driver
#   scripts/setup.sh --portable      skip the copy tuned for this processor. By default, after the portable build,
#                                    scripts/build-native.sh builds one with -C target-cpu=native and setup uses it
#                                    only if its answers are byte-identical (the idea of GTOpen 1.51); release only
#   scripts/setup.sh --profile P     cargo profile (default release; CI uses fast-test)
#   scripts/setup.sh --no-verify     skip the GPU solve at the end
#   scripts/setup.sh --skill         at the end, give AI agents the skill that uses Theta (scripts/install-skill.sh: text files in
#                                    ~/.claude/skills/theta). Asked when left out; --yes alone does not do it
#
# What it installs, and never: Rust through the official rustup installer (asked first; the only download run as a
# script); on Linux only user-space packages through the system's package manager (asked first, sudo when not root):
# the Vulkan loader and vulkaninfo, Mesa's Vulkan driver for AMD and Intel GPUs, and for NVIDIA the graphics libraries
# of exactly the version of the running kernel driver (the distribution's package of that version on a normal host;
# inside a container, the libraries extracted from NVIDIA's own installer of that version: only its self-extractor
# runs, with -x, so no kernel module is built and nothing the container runtime mounted is replaced). Never a kernel driver, never a different driver version: when
# the versions cannot be matched it says so and theta stays on the CPU. Safe to run again (installs only what is
# missing). macOS needs no GPU driver (Metal is part of the system).
#
# Exit status: 0 done (the GPU path works, or there is no GPU and the CPU build is the right one); 1 a step failed
# (an install refused or failed that the build needs, the build itself); 2 usage; 3 a GPU was found (or --gpu asked
# for) but solves cannot use it yet; the summary says why and the fix.
#
# Test overrides (CI checks the package logic in containers without a GPU): THETA_SETUP_GPU=nvidia:VERSION[:NAME],
# amd, intel or none replaces the GPU detection; THETA_SETUP_CONTAINER=0|1 the container detection;
# THETA_NVIDIA_VERSION the NVIDIA driver version. docs/PLATFORMS.md, "Setup".
set -u

ROOT=$(cd "$(dirname "$0")/.." && pwd)
YES=0; DRY=0; DEPS_ONLY=0; FORCE=; NATIVE=1; PROFILE=release; VERIFY=1; SKILL=0
usage() { sed -n '2,/^set -u/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; }
while [ $# -gt 0 ]; do
  case $1 in
    -y|--yes) YES=1 ;;
    -n|--dry-run) DRY=1 ;;
    --deps-only) DEPS_ONLY=1 ;;
    --gpu) FORCE=gpu ;;
    --cpu) FORCE=cpu ;;
    --native) NATIVE=1 ;;
    --portable|--no-native) NATIVE=0 ;;
    --profile) [ $# -ge 2 ] || { usage; exit 2; }; PROFILE=$2; shift ;;
    --profile=*) PROFILE=${1#--profile=} ;;
    --no-verify) VERIFY=0 ;;
    --skill) SKILL=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "setup.sh: unknown option $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

# ---------------------------------------------------------------------------------------------------------------
# Output and consent.
INSTALLED=; SKIPPED=; PROBLEM=; FIX=
say() { printf '[setup] %s\n' "$*"; }
warn() { printf '[setup] WARNING: %s\n' "$*" >&2; }
add() { eval "cur=\${$1}"; if [ -n "$cur" ]; then eval "$1=\"\$cur; \$2\""; else eval "$1=\"\$2\""; fi; }
problem() { [ -n "$PROBLEM" ] || { PROBLEM=$1; FIX=${2:-}; }; }
have() { command -v "$1" >/dev/null 2>&1; }

# ask QUESTION: yes with --yes; no in a dry run or without a terminal to ask on.
ask() {
  [ "$DRY" = 1 ] && return 1
  [ "$YES" = 1 ] && return 0
  if [ ! -t 0 ]; then say "$1 [no terminal to ask on: skipped; rerun with --yes to accept]"; return 1; fi
  printf '[setup] %s [y/N] ' "$1"
  read -r answer || return 1
  case $answer in y|Y|yes|YES|Yes) return 0 ;; *) return 1 ;; esac
}

IS_ROOT=0; [ "$(id -u)" = 0 ] && IS_ROOT=1
SUDO=; [ "$IS_ROOT" = 1 ] || SUDO=sudo
# as_root CMD...: run as root (sudo when not root). In a dry run: print only.
as_root() {
  if [ "$DRY" = 1 ]; then say "would run: ${SUDO:+$SUDO }$*"; return 0; fi
  say "running: ${SUDO:+$SUDO }$*"
  if [ "$IS_ROOT" = 1 ]; then "$@"; elif have sudo; then sudo "$@"; else
    warn "not root and no sudo: run this yourself: $*"; return 1; fi
}

# ---------------------------------------------------------------------------------------------------------------
# The system.
OS=$(uname -s); ARCH=$(uname -m)
case $ARCH in amd64) ARCH=x86_64 ;; arm64) [ "$OS" = Linux ] && ARCH=aarch64 ;; esac
DISTRO=; DISTRO_ID=; DISTRO_LIKE=; PM=
if [ "$OS" = Linux ] && [ -r /etc/os-release ]; then
  DISTRO=$(. /etc/os-release; echo "${PRETTY_NAME:-$ID}")
  DISTRO_ID=$(. /etc/os-release; echo "${ID:-}")
  DISTRO_LIKE=$(. /etc/os-release; echo "${ID_LIKE:-}")
fi
case $OS in
  Linux) for p in apt-get dnf yum zypper pacman apk; do have $p && { PM=$p; break; }; done ;;
  FreeBSD) DISTRO="FreeBSD $(uname -r)"; PM=pkg ;;
  Darwin) DISTRO="macOS $(sw_vers -productVersion 2>/dev/null)"; have brew && PM=brew ;;
esac
[ "$PM" = yum ] && have dnf && PM=dnf

CONTAINER=0
if [ -n "${THETA_SETUP_CONTAINER:-}" ]; then CONTAINER=$THETA_SETUP_CONTAINER
elif [ "$OS" = Linux ]; then
  if [ -f /.dockerenv ] || [ -f /run/.containerenv ] || [ -n "${container:-}" ] || [ -n "${RUNPOD_POD_ID:-}" ] \
     || grep -qaE 'docker|kubepods|containerd|libpod|lxc' /proc/1/cgroup 2>/dev/null \
     || { have systemd-detect-virt && systemd-detect-virt -cq 2>/dev/null; }; then CONTAINER=1; fi
fi

CPU=; THREADS=
case $OS in
  Linux)
    CPU=$(grep -m1 -E '^model name' /proc/cpuinfo 2>/dev/null | cut -d: -f2- | sed 's/^ *//')
    [ -n "$CPU" ] || CPU=$(lscpu 2>/dev/null | grep -m1 -E '^Model name' | cut -d: -f2- | sed 's/^ *//')
    THREADS=$(nproc 2>/dev/null || getconf _NPROCESSORS_ONLN) ;;
  Darwin) CPU=$(sysctl -n machdep.cpu.brand_string 2>/dev/null); THREADS=$(sysctl -n hw.ncpu 2>/dev/null) ;;
  FreeBSD) CPU=$(sysctl -n hw.model 2>/dev/null); THREADS=$(sysctl -n hw.ncpu 2>/dev/null) ;;
esac

# ---------------------------------------------------------------------------------------------------------------
# The GPUs. HAS_NVIDIA / HAS_AMD / HAS_INTEL; GPU_NAMES; NV_VERSION (the running NVIDIA kernel driver's version).
HAS_NVIDIA=0; HAS_AMD=0; HAS_INTEL=0; HAS_APPLE=0; GPU_NAMES=; NV_VERSION=${THETA_NVIDIA_VERSION:-}
vendor_seen() {
  case $1 in
    *10de*|*10DE*|*NVIDIA*|*nvidia*) HAS_NVIDIA=1 ;;
    *1002*|*AMD*|*ATI*|*Radeon*) HAS_AMD=1 ;;
    *8086*|*Intel*) HAS_INTEL=1 ;;
  esac
}
if [ -n "${THETA_SETUP_GPU:-}" ]; then
  case $THETA_SETUP_GPU in
    nvidia*) HAS_NVIDIA=1; v=$(echo "$THETA_SETUP_GPU" | cut -d: -f2 -s); [ -n "$v" ] && NV_VERSION=$v
             GPU_NAMES=$(echo "$THETA_SETUP_GPU" | cut -d: -f3- -s); [ -n "$GPU_NAMES" ] || GPU_NAMES="NVIDIA GPU" ;;
    amd) HAS_AMD=1; GPU_NAMES="AMD GPU (THETA_SETUP_GPU)" ;;
    intel) HAS_INTEL=1; GPU_NAMES="Intel GPU (THETA_SETUP_GPU)" ;;
    none) ;;
  esac
elif [ "$OS" = Linux ]; then
  for f in /sys/class/drm/card[0-9]*/device/vendor; do
    case $f in *-*) continue ;; esac
    [ -r "$f" ] && vendor_seen "$(cat "$f")"
  done
  if have lspci; then
    # Display controllers by PCI class (0300 VGA, 0302 3D, 0380 other): "Non-VGA unclassified device" is not one.
    names=$(lspci -nn 2>/dev/null | grep -E '\[03(00|02|80)\]:' | sed 's/^[^ ]* //; s/^[^:]*: //')
    for v in 10de 1002 8086; do echo "$names" | grep -q "\[$v:" && vendor_seen "$v"; done
    GPU_NAMES=$(echo "$names" | sed 's/ \[[0-9a-f]\{4\}:[0-9a-f]\{4\}\]//; s/ (rev [0-9a-f]*)//' | paste -sd, - | sed 's/,/, /g')
  fi
  if [ -r /proc/driver/nvidia/version ]; then
    HAS_NVIDIA=1
    [ -n "$NV_VERSION" ] || NV_VERSION=$(grep -oE '[0-9]{3}\.[0-9]+(\.[0-9]+)?' /proc/driver/nvidia/version | head -1)
  fi
  if have nvidia-smi; then
    q=$(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null | head -1)
    if [ -n "$q" ]; then
      HAS_NVIDIA=1
      [ -n "$NV_VERSION" ] || NV_VERSION=$(echo "$q" | cut -d, -f2 | tr -d ' ')
      case $GPU_NAMES in *NVIDIA*|*nvidia*) ;; *) GPU_NAMES="${GPU_NAMES:+$GPU_NAMES, }$(echo "$q" | cut -d, -f1)" ;; esac
    fi
  fi
  [ -n "$GPU_NAMES" ] || { [ "$HAS_NVIDIA" = 1 ] && GPU_NAMES="NVIDIA GPU"; }
elif [ "$OS" = FreeBSD ]; then
  d=$(pciconf -lv 2>/dev/null | grep -B3 -E 'class *= display' | grep -E 'vendor|device' | cut -d"'" -f2)
  vendor_seen "$d"; GPU_NAMES=$(echo "$d" | paste -sd' ' -)
elif [ "$OS" = Darwin ]; then
  GPU_NAMES=$(system_profiler SPDisplaysDataType 2>/dev/null | grep -E 'Chipset Model' | cut -d: -f2- | sed 's/^ *//' | paste -sd, - | sed 's/,/, /g')
  [ "$ARCH" = arm64 ] && HAS_APPLE=1
fi
HAS_GPU=0; [ "$HAS_NVIDIA$HAS_AMD$HAS_INTEL$HAS_APPLE" != 0000 ] && HAS_GPU=1
WANT_GPU=$HAS_GPU; [ "$FORCE" = gpu ] && WANT_GPU=1; [ "$FORCE" = cpu ] && WANT_GPU=0

say "system: $OS $ARCH${DISTRO:+ ($DISTRO)}${PM:+, packages: $PM}$( [ "$CONTAINER" = 1 ] && echo ', in a container')"
say "cpu: ${CPU:-unknown} (${THREADS:-?} threads)"
say "gpu: ${GPU_NAMES:-none found}${NV_VERSION:+ (NVIDIA driver $NV_VERSION)}"

# ---------------------------------------------------------------------------------------------------------------
# Packages: installed?, available version, install.
pkg_installed() {
  case $PM in
    apt-get) dpkg-query -W -f='${Status}' "$1" 2>/dev/null | grep -q 'install ok installed' ;;
    dnf|yum|zypper) rpm -q "$1" >/dev/null 2>&1 ;;
    pacman) pacman -Q "$1" >/dev/null 2>&1 ;;
    apk) apk info -e "$1" >/dev/null 2>&1 ;;
    pkg) pkg info -e "$1" >/dev/null 2>&1 ;;
    *) return 1 ;;
  esac
}
# pkg_version NAME: the version the package manager would install (empty: unknown or not available).
pkg_version() {
  case $PM in
    apt-get) apt-cache policy "$1" 2>/dev/null | sed -n 's/^ *Candidate: *//p' | grep -v '(none)' ;;
    dnf|yum) $PM -q info "$1" 2>/dev/null | sed -n 's/^Version *: *//p' | head -1 ;;
    zypper) zypper -q info "$1" 2>/dev/null | sed -n 's/^Version *: *//p' | head -1 ;;
    pacman) { pacman -Si "$1" 2>/dev/null || pacman -Qi "$1" 2>/dev/null; } | sed -n 's/^Version *: *//p' | head -1 ;;
    apk) apk policy "$1" 2>/dev/null | sed -n '2s/^ *\([^:]*\):.*/\1/p' ;;
  esac
}
APT_UPDATED=0
pm_refresh() {
  [ "$PM" = apt-get ] && [ "$APT_UPDATED" = 0 ] || return 0
  APT_UPDATED=1; as_root env DEBIAN_FRONTEND=noninteractive apt-get update -qq
}
# install WHY PKG...: the missing ones, after asking. Returns 1 when something is still missing.
install() {
  why=$1; shift; missing=
  for p in "$@"; do pkg_installed "$p" || missing="$missing $p"; done
  missing=${missing# }
  if [ -z "$missing" ]; then say "$why: already installed ($*)"; return 0; fi
  case $PM in
    apt-get) cmd="env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $missing" ;;
    dnf|yum) cmd="$PM install -y $missing" ;;
    zypper) cmd="zypper --non-interactive install --no-recommends $missing" ;;
    pacman) if [ "$CONTAINER" = 1 ]; then cmd="pacman -Syu --needed --noconfirm $missing"; else cmd="pacman -S --needed --noconfirm $missing"; fi ;;
    apk) cmd="apk add --no-cache $missing" ;;
    pkg) cmd="pkg install -y $missing" ;;
    *) warn "$why: no known package manager; install these yourself: $missing"; add SKIPPED "$missing"; return 1 ;;
  esac
  if [ "$DRY" = 1 ]; then say "$why: would install $missing"; as_root $cmd; return 0; fi
  if ! ask "$why: install $missing (${SUDO:+$SUDO }$cmd)?"; then
    add SKIPPED "$missing"; say "$why: skipped; to do it yourself: ${SUDO:+$SUDO }$cmd"; return 1
  fi
  pm_refresh
  # shellcheck disable=SC2086
  if as_root $cmd; then add INSTALLED "$missing"; return 0; fi
  warn "$why: the install failed"; add SKIPPED "$missing"; return 1
}

# ---------------------------------------------------------------------------------------------------------------
# Vulkan (Linux, FreeBSD): the devices vulkaninfo lists, as "type|name|driver" lines.
vk_devices() {
  have vulkaninfo || return 0
  # "key = value" (vulkaninfo 1.3) or "key: value"; a device starts at a line beginning with GPU (GPU0:, GPU id ...).
  # Plain sh, no awk: minimal images (openSUSE's) have none.
  VK_LOADER_DEBUG=none vulkaninfo --summary 2>/dev/null | {
    t=; n=; d=
    while IFS= read -r line; do
      case $line in
        GPU*) [ -n "$n" ] && echo "$t|$n|$d"; t=; n=; d= ;;
        *deviceType*) t=$(echo "$line" | sed 's/^[^=:]*[=:][[:space:]]*//; s/PHYSICAL_DEVICE_TYPE_//') ;;
        *deviceName*) n=$(echo "$line" | sed 's/^[^=:]*[=:][[:space:]]*//') ;;
        *driverName*) d=$(echo "$line" | sed 's/^[^=:]*[=:][[:space:]]*//') ;;
      esac
    done
    [ -n "$n" ] && echo "$t|$n|$d"
  } | sed 's/ *|/|/g; s/ *$//'
}
vk_hardware() { vk_devices | grep -vE '^CPU\|' ; }
vk_has() { vk_devices | grep -qiE "$1"; }

# Where this system keeps 64-bit libraries (the NVIDIA libraries go next to the ones the container runtime mounted).
lib_dir() {
  d=$(ldconfig -p 2>/dev/null | grep -E 'lib(cuda|nvidia-ml)\.so\.1 .*(x86-64|AArch64)' | head -1 | sed 's/.*=> //')
  [ -n "$d" ] && { dirname "$d"; return; }
  for d in "/usr/lib/$ARCH-linux-gnu" /usr/lib64 /usr/lib; do [ -d "$d" ] && { echo "$d"; return; }; done
}
nv_icd() { ls /usr/share/vulkan/icd.d/nvidia_icd*.json /etc/vulkan/icd.d/nvidia_icd*.json 2>/dev/null | head -1; }
write_nv_icd() { # [template]
  f=/usr/share/vulkan/icd.d/nvidia_icd.json
  if [ -n "${1:-}" ] && [ -f "$1" ]; then body=$(sed 's/__NV_VK_ICD__/libGLX_nvidia.so.0/' "$1")
  else body='{ "file_format_version": "1.0.0", "ICD": { "library_path": "libGLX_nvidia.so.0", "api_version": "1.3.0" } }'; fi
  if [ "$DRY" = 1 ]; then say "would write $f (Vulkan ICD: libGLX_nvidia.so.0)"; return 0; fi
  as_root mkdir -p /usr/share/vulkan/icd.d && printf '%s\n' "$body" | as_root tee "$f" >/dev/null && add INSTALLED "$f"
}

# The user-space Vulkan loader, vulkaninfo, and what the NVIDIA libraries link against.
loader_pkgs() {
  case $PM in
    apt-get) echo "libvulkan1 vulkan-tools" ;;
    dnf|yum) echo "vulkan-loader vulkan-tools" ;;
    zypper) echo "libvulkan1 vulkan-tools" ;;
    pacman) echo "vulkan-icd-loader vulkan-tools" ;;
    apk) echo "vulkan-loader vulkan-tools" ;;
    pkg) echo "vulkan-loader vulkan-tools" ;;
  esac
}
mesa_pkgs() { # amd|intel|soft
  case $PM:$1 in
    apt-get:*) echo "mesa-vulkan-drivers" ;;
    dnf:*|yum:*) echo "mesa-vulkan-drivers" ;;
    zypper:amd) echo "libvulkan_radeon" ;; zypper:intel) echo "libvulkan_intel" ;; zypper:soft) echo "libvulkan_lvp" ;;
    pacman:amd) echo "vulkan-radeon" ;; pacman:intel) echo "vulkan-intel" ;; pacman:soft) echo "vulkan-swrast" ;;
    apk:amd) echo "mesa-vulkan-ati" ;; apk:intel) echo "mesa-vulkan-intel" ;; apk:soft) echo "mesa-vulkan-swrast" ;;
    pkg:*) echo "mesa-dri" ;;
  esac
}
nv_runtime_pkgs() { # what NVIDIA's GLX/Vulkan libraries need from the system (libglvnd, X11 client libs)
  case $PM in
    apt-get) echo "libglvnd0 libx11-6 libxext6 libegl1 ca-certificates curl" ;;
    dnf|yum) echo "libglvnd libglvnd-glx libglvnd-egl libX11 libXext ca-certificates curl" ;;
    zypper) echo "libglvnd libX11-6 libXext6 ca-certificates curl" ;;
    pacman) echo "libglvnd libx11 libxext ca-certificates curl" ;;
  esac
}

# NVIDIA on a normal host: the distribution's package of exactly the running driver's version.
# Prints "PACKAGE..." to install, or nothing when no package of that version is available.
nv_host_pkgs() {
  V=$NV_VERSION; M=${V%%.*}
  case $PM in
    apt-get)
      for p in libnvidia-gl-$M-server libnvidia-gl-$M; do
        case $p in *-server) pkg_installed "libnvidia-compute-$M-server" || continue ;; esac
        case $(pkg_version "$p") in *"$V"*) echo "$p"; return ;; esac
      done
      case $(pkg_version nvidia-vulkan-icd) in *"$V"*) echo "nvidia-vulkan-icd libgl1-nvidia-glvnd-glx"; return ;; esac ;;  # Debian
    dnf|yum)
      for p in xorg-x11-drv-nvidia-libs nvidia-driver-libs; do  # RPM Fusion; NVIDIA's own repository
        case $(pkg_version "$p") in "$V"|"$V"-*|*:"$V"*) echo "$p"; return ;; esac
      done ;;
    pacman) case $(pkg_version nvidia-utils) in "$V"-*|"$V") echo "nvidia-utils"; return ;; esac ;;
    zypper)
      for p in nvidia-gl-G06 nvidia-gl-G05; do
        case $(pkg_version "$p") in "$V"|"$V"-*|*:"$V"*) echo "$p"; return ;; esac
      done ;;
  esac
}

# NVIDIA in a container: the graphics libraries of the host driver's version, extracted from NVIDIA's installer
# (downloaded over HTTPS from nvidia.com; the installer checks its own archive's checksum when extracting, which guards
# against a damaged download, not a forged one; only its self-extractor runs, with -x: no kernel module, no file the
# runtime mounted is replaced). Proven on a Runpod L4 (results/gpu_cloud_2026-12-19_nvidia_l4_phase0,
# scripts/gpu-cloud/nvidia_vulkan.sh).
nv_from_installer() {
  V=$NV_VERSION
  case $ARCH in x86_64|aarch64) ;; *) problem "no NVIDIA installer for $ARCH" ""; return 1 ;; esac
  LIB=$(lib_dir)
  run_name=NVIDIA-Linux-$ARCH-$V.run
  if [ "$DRY" = 1 ]; then
    say "would download $run_name from download.nvidia.com, extract it (not run it) and copy its libnvidia* / libGLX_nvidia libraries of $V that are missing into $LIB, then ldconfig"
    [ -n "$(nv_icd)" ] || write_nv_icd
    return 0
  fi
  ask "NVIDIA $V: add the driver's Vulkan / GL user-space libraries from NVIDIA's installer for $V (extracted, not run; into $LIB)?" \
    || { add SKIPPED "NVIDIA $V graphics libraries"; problem "the NVIDIA Vulkan libraries of driver $V are not installed (declined)" "scripts/setup.sh --yes"; return 1; }
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/theta-nv.XXXXXX") || return 1
  ok=0
  for u in "https://us.download.nvidia.com/tesla/$V/$run_name" \
           "https://download.nvidia.com/XFree86/Linux-$ARCH/$V/$run_name" \
           "https://us.download.nvidia.com/XFree86/Linux-$ARCH/$V/$run_name"; do
    say "download $u"
    if have curl; then curl -fsSL --proto '=https' --retry 3 -m 600 -o "$tmp/$run_name" "$u" && { ok=1; break; }
    elif have wget; then wget -q --https-only -O "$tmp/$run_name" "$u" && { ok=1; break; }; fi
  done
  if [ "$ok" = 0 ]; then
    rm -rf "$tmp"; problem "could not download NVIDIA's installer for driver $V" "download $run_name from nvidia.com and rerun"; return 1
  fi
  (cd "$tmp" && sh "./$run_name" -x >/dev/null) || { rm -rf "$tmp"; problem "NVIDIA's installer for $V did not extract (checksum?)" ""; return 1; }
  ext="$tmp/NVIDIA-Linux-$ARCH-$V"
  n=0; added=
  for f in "$ext"/lib*.so."$V"; do
    b=$(basename "$f")
    # NVIDIA's own driver libraries only: the installer also carries glvnd's libEGL / libGL / libGLX / libGLdispatch,
    # which would shadow the system's (libglvnd, installed above).
    case $b in *nvidia*) ;; *) continue ;; esac
    case $b in libnvidia-gtk*|libnvidia-wayland-client*) continue ;; esac
    [ -e "$LIB/$b" ] && continue
    as_root cp "$f" "$LIB/$b" >/dev/null && n=$((n + 1)) && added="$added $b"
  done
  as_root ldconfig
  say "added $n libraries of driver $V:$added"
  add INSTALLED "NVIDIA $V Vulkan/GL libraries ($n, from NVIDIA's installer, extracted)"
  tpl=; for t in "$ext/nvidia_icd.json.template" "$ext/nvidia_icd.json"; do [ -f "$t" ] && { tpl=$t; break; }; done
  [ -n "$(nv_icd)" ] || write_nv_icd "$tpl"
  rm -rf "$tmp"
}

# The driver's Vulkan needs libGLX_nvidia and libnvidia-glvkspirv of the running version. Some GPU clouds mount them
# and only the ICD file is missing (Runpod RTX 4090, ubuntu:24.04 image, driver 580.173.02); others mount neither
# (Runpod L4, runpod/pytorch image, 595.112.13): then they come from NVIDIA's installer.
nv_libs_present() {
  LIB=$(lib_dir)
  for l in libGLX_nvidia libnvidia-glvkspirv; do
    [ -e "$LIB/$l.so.$NV_VERSION" ] || ldconfig -p 2>/dev/null | grep -q "$l.so.$NV_VERSION" || return 1
  done
}

setup_nvidia() {
  if [ -z "$NV_VERSION" ]; then
    problem "an NVIDIA GPU is present but its kernel driver is not loaded (no /proc/driver/nvidia/version, no nvidia-smi)" \
      "install NVIDIA's driver for this system (the kernel part; setup.sh never installs kernel drivers), reboot, rerun scripts/setup.sh"
    return 1
  fi
  if vk_has '\|NVIDIA'; then say "NVIDIA: Vulkan already sees the GPU"; return 0; fi
  if [ "$PM" = apk ]; then
    problem "NVIDIA's driver does not support musl (Alpine)" "use a glibc distribution or container (Debian, Ubuntu, Fedora)"; return 1
  fi
  if [ "$OS" = FreeBSD ]; then
    problem "Vulkan does not see the NVIDIA GPU" "pkg install nvidia-driver (its kernel module and Vulkan driver; FreeBSD Handbook, Graphics), reboot"
    return 1
  fi
  if nv_libs_present; then
    # Mounted by the container runtime (or a .run install): libGLX_nvidia still needs libglvnd's libGLdispatch and the
    # X11 client libraries, which a bare image lacks; without them the loader skips the ICD and Vulkan lists no device
    # (Runpod RTX 4090, ubuntu:24.04, driver 580.196.07: results/gpu_cloud_2026-12-20_setup_check).
    install "NVIDIA $NV_VERSION libraries' dependencies" $(nv_runtime_pkgs) || true
    if [ -n "$(nv_icd)" ]; then
      say "NVIDIA: the $NV_VERSION Vulkan libraries and the ICD are present"
    else
      say "NVIDIA: the $NV_VERSION Vulkan libraries are present (mounted); only the Vulkan ICD file is missing"
      if [ "$DRY" = 1 ] || ask "NVIDIA $NV_VERSION: write the Vulkan ICD file /usr/share/vulkan/icd.d/nvidia_icd.json (${SUDO:+$SUDO }tee)?"; then
        write_nv_icd
      else
        add SKIPPED "the NVIDIA Vulkan ICD file"; problem "the NVIDIA Vulkan ICD file is missing (declined)" "scripts/setup.sh --yes"; return 1
      fi
    fi
  elif [ "$CONTAINER" = 1 ]; then
    install "NVIDIA $NV_VERSION libraries' dependencies" $(nv_runtime_pkgs) || true
    nv_from_installer || return 1
  else
    # No package lists yet (a fresh image): refreshing them runs apt-get update as root, so it is asked first.
    if [ "$PM" = apt-get ] && [ "$DRY" = 0 ] && [ -z "$(ls /var/lib/apt/lists/*Packages 2>/dev/null | head -1)" ]; then
      ask "refresh the package lists (${SUDO:+$SUDO }apt-get update) to look for the NVIDIA $NV_VERSION package?" && pm_refresh
    fi
    pk=$(nv_host_pkgs)
    M=${NV_VERSION%%.*}
    if [ -z "$pk" ] && [ "$DRY" = 1 ]; then
      say "would install the NVIDIA $NV_VERSION user-space Vulkan package if $PM has exactly that version (none matches in the current package lists; checked again after a refresh)"
    elif [ -n "$pk" ]; then
      install "NVIDIA $NV_VERSION Vulkan driver (user space)" $pk || return 1
      [ -n "$(nv_icd)" ] || write_nv_icd
    else
      case $PM in
        apt-get) want="libnvidia-gl-$M (Ubuntu) or nvidia-vulkan-icd (Debian)" ;;
        dnf|yum) want="xorg-x11-drv-nvidia-libs (RPM Fusion)" ;; pacman) want="nvidia-utils" ;;
        zypper) want="nvidia-gl-G06" ;; *) want="the NVIDIA GL/Vulkan user-space package" ;;
      esac
      problem "no package of the NVIDIA Vulkan libraries matches the running driver $NV_VERSION ($want); a different version would not work with the loaded kernel module, so theta stays on the CPU" \
        "update the driver and its user-space package together (one version), reboot, rerun scripts/setup.sh"
      return 1
    fi
  fi
}

setup_gpu_linux() {
  [ "$WANT_GPU" = 1 ] || return 0
  install "Vulkan loader" $(loader_pkgs) || { problem "the Vulkan loader is not installed" "scripts/setup.sh (accept the install), or: $(loader_pkgs)"; }
  if [ "$HAS_AMD" = 1 ] || [ "$HAS_INTEL" = 1 ]; then
    v=; [ "$HAS_AMD" = 1 ] && v=amd; [ "$HAS_INTEL" = 1 ] && v="${v:+$v }intel"
    pk=; for x in $v; do pk="$pk $(mesa_pkgs $x)"; done
    install "Mesa Vulkan driver ($v)" $(echo "$pk" | tr ' ' '\n' | sort -u | tr '\n' ' ') || problem "Mesa's Vulkan driver is not installed" "install$pk"
  fi
  [ "$HAS_NVIDIA" = 1 ] && { setup_nvidia || true; }
  if [ "$HAS_GPU" = 0 ] && [ "$FORCE" = gpu ]; then
    install "Mesa lavapipe (a Vulkan driver on the CPU, for --gpu without a GPU)" $(mesa_pkgs soft) || true
  fi
  # A GPU's device node must be readable by this user (render / video group).
  if [ "$OS" = Linux ] && [ "$HAS_AMD$HAS_INTEL" != 00 ] && [ "$IS_ROOT" = 0 ]; then
    for r in /dev/dri/renderD*; do
      [ -e "$r" ] && ! [ -r "$r" ] && problem "this user cannot open $r" "sudo usermod -aG render,video $(id -un), then log in again"
    done
  fi
}

# ---------------------------------------------------------------------------------------------------------------
# Rust and a C compiler (mimalloc, zstd and QuickJS compile a little C).
setup_rust() {
  [ -x "$HOME/.cargo/bin/cargo" ] && case ":$PATH:" in *":$HOME/.cargo/bin:"*) ;; *) PATH="$HOME/.cargo/bin:$PATH" ;; esac
  if have cargo; then say "rust: $(cargo --version 2>/dev/null)"; RUST="$(cargo --version 2>/dev/null | cut -d' ' -f1-2)"; else
    RUST=
    if [ "$DRY" = 1 ]; then say "would install Rust with the official rustup installer: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0"
    elif ask "Rust (cargo) is not installed. Install it with the official rustup installer (https://sh.rustup.rs, into ~/.cargo)?"; then
      have curl || install "curl (for rustup)" curl || { problem "no curl to fetch rustup" "install curl"; return 1; }
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 || { problem "rustup failed" "see https://rustup.rs"; return 1; }
      PATH="$HOME/.cargo/bin:$PATH"; RUST="$(cargo --version | cut -d' ' -f1-2) (installed by rustup)"; add INSTALLED "Rust (rustup)"
    else
      problem "Rust is not installed" "install it from https://rustup.rs, then rerun scripts/setup.sh"; return 1
    fi
  fi
  if [ "$OS" = Darwin ]; then xcode-select -p >/dev/null 2>&1 && return 0; else have cc || have gcc || have clang && return 0; fi
  {
    case $OS:$PM in
      Darwin:*) if [ "$DRY" = 1 ]; then say "would run: xcode-select --install (the Command Line Tools: a C compiler and git)"
                elif ask "The Command Line Tools (a C compiler) are missing: run xcode-select --install (a system dialog)?"; then
                  xcode-select --install; problem "finish the Command Line Tools install in the dialog" "then rerun scripts/setup.sh"; return 1
                else problem "no C compiler" "xcode-select --install"; return 1; fi ;;
      *:apt-get) install "C compiler" build-essential pkg-config ;;
      *:dnf|*:yum) install "C compiler" gcc gcc-c++ make pkgconf-pkg-config ;;
      *:zypper) install "C compiler" gcc gcc-c++ make pkg-config ;;
      *:pacman) install "C compiler" base-devel ;;
      *:apk) install "C compiler" build-base pkgconf ;;
      *:pkg) true ;;  # FreeBSD's base system has clang
    esac || { problem "no C compiler" "install gcc or clang"; return 1; }
  }
}

# ---------------------------------------------------------------------------------------------------------------
# The plan: features by system and GPU.
FEATURE=; WHY_FEATURE=
case $OS in
  Darwin)
    if [ "$FORCE" = cpu ]; then WHY_FEATURE="--cpu"
    elif [ "$ARCH" = arm64 ]; then FEATURE=gpu; WHY_FEATURE="Apple silicon: the Metal kernel"
    else WHY_FEATURE="Intel Mac: theta's Metal kernel is built for Apple silicon"; [ "$FORCE" = gpu ] && warn "--gpu ignored on an Intel Mac"; fi ;;
  *)
    # CubeCL is the GPU kernel off the Mac (2026-12-20; the hand-written WGSL kernel was retired 2026-12-22). CUDA
    # (gpu-cubecl-cuda) after the NVIDIA session.
    if [ "$WANT_GPU" = 1 ]; then FEATURE=gpu-cubecl; WHY_FEATURE="the CubeCL kernel (Vulkan)$( [ "$HAS_GPU" = 0 ] && echo ', --gpu without a GPU found')"
    else WHY_FEATURE=$( [ "$FORCE" = cpu ] && echo "--cpu" || echo "no GPU found"); fi ;;
esac
FEATURES=; [ -n "$FEATURE" ] && FEATURES="theta-cli/$FEATURE,theta-server/$FEATURE"
[ "$DEPS_ONLY" = 1 ] || say "build: ${FEATURE:-CPU only} ($WHY_FEATURE)"

# ---------------------------------------------------------------------------------------------------------------
# Run.
FAIL=0
[ "$DEPS_ONLY" = 1 ] || setup_rust || FAIL=1
case $OS in Linux|FreeBSD) setup_gpu_linux ;; esac

VK_LINE=
if [ "$OS" != Darwin ] && [ "$WANT_GPU" = 1 ] && [ "$DRY" = 0 ]; then
  if have vulkaninfo; then
    hw=$(vk_hardware); all=$(vk_devices)
    VK_LINE=$(echo "${hw:-$all}" | head -3 | sed -n 's/^\([^|]*\)|\([^|]*\)|\(.*\)$/\2 (\1, \3)/p' | paste -sd';' - | sed 's/;/; /g')
    say "vulkan: ${VK_LINE:-no device}"
    # No device: the loader's own errors (an ICD whose library will not load says why here), then the device list.
    [ -n "$all" ] || VK_LOADER_DEBUG=error vulkaninfo --summary 2>&1 | grep -iE 'error|fail|cannot|not found|^Devices|GPU[0-9]|deviceName' \
      | head -20 | sed 's/^/[setup] vulkaninfo: /'
    if [ "$HAS_NVIDIA" = 1 ] && ! echo "$all" | grep -qi nvidia; then
      problem "Vulkan does not see the NVIDIA GPU${NV_VERSION:+ (driver $NV_VERSION)}" "${FIX:-run scripts/setup.sh again and accept the NVIDIA install; details: VK_LOADER_DEBUG=error vulkaninfo --summary}"
    elif [ "$HAS_GPU" = 1 ] && [ -z "$hw" ]; then
      problem "Vulkan lists no hardware GPU (only ${all:-nothing})" "${FIX:-install the Vulkan driver of the GPU (scripts/setup.sh), check VK_LOADER_DEBUG=error vulkaninfo --summary}"
    elif [ -z "$all" ]; then
      problem "Vulkan lists no device" "${FIX:-install the Mesa Vulkan driver (lavapipe for --gpu without a GPU)}"
    fi
  else
    problem "vulkaninfo is missing, so the Vulkan driver cannot be checked" "install $(loader_pkgs)"
  fi
fi

BUILD_LINE=; BIN_DIR=; GPU_LINE=; NATIVE_LINE=
case $PROFILE in release) pdir=release ;; dev) pdir=debug ;; *) pdir=$PROFILE ;; esac
# The build tuned for this processor (default, as GTOpen 1.51 does): only for the release profile, and build-native.sh
# needs bash and Python (snake / python3) for its same-bits check.
if [ "$NATIVE" = 1 ] && [ "$PROFILE" != release ]; then NATIVE=0; NATIVE_LINE="skipped (--profile $PROFILE; the tuned build is release only)"; fi
if [ "$NATIVE" = 1 ] && ! have bash; then NATIVE=0; NATIVE_LINE="skipped (no bash for scripts/build-native.sh)"; fi
# Its same-bits check reads the answers with Python (scripts/same-bits.sh): bare images (ubuntu:24.04) have none, and
# without it every case printed "NO OUTPUT" and the tuned build was thrown away after building it
# (results/gpu_cloud_2026-12-20_setup_check). Install python3 (asked), or skip the tuned build before building it.
if [ "$NATIVE" = 1 ] && [ "$DEPS_ONLY" = 0 ] && [ "$FAIL" = 0 ] && ! have snake && ! have python3 && ! have python; then
  case $PM in pacman) py=python ;; apt-get|dnf|yum|zypper|apk|pkg) py=python3 ;; *) py= ;; esac
  if [ -z "$py" ] || ! install "Python (the tuned build's same-bits check)" $py || { [ "$DRY" = 0 ] && ! have python3 && ! have python; }; then
    NATIVE=0; NATIVE_LINE="skipped (no Python for its same-bits check; install python3 and rerun, or --portable)"
  fi
fi
[ "$NATIVE" = 0 ] && [ -z "$NATIVE_LINE" ] && NATIVE_LINE="skipped (--portable)"
if [ "$DEPS_ONLY" = 0 ] && [ "$FAIL" = 0 ]; then
  cmd="cargo build --profile $PROFILE --locked -p theta-cli -p theta-server -p theta-pio${FEATURES:+ --features $FEATURES}"
  ncmd="THETA_FEATURES=$FEATURES scripts/build-native.sh"
  if [ "$DRY" = 1 ]; then
    say "would build: $cmd"; BUILD_LINE="$cmd (dry run)"
    if [ "$NATIVE" = 1 ]; then say "would build the copy tuned for this processor: $ncmd (used only if its answers are byte-identical)"; NATIVE_LINE="$ncmd (dry run)"; fi
  else
    say "building: $cmd"
    t0=$(date +%s)
    (cd "$ROOT" && cargo build --profile "$PROFILE" --locked -p theta-cli -p theta-server -p theta-pio ${FEATURES:+--features "$FEATURES"}); rc=$?
    BIN_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/$pdir"
    t=$(( $(date +%s) - t0 ))
    if [ "$rc" = 0 ] && [ -x "$BIN_DIR/theta" ]; then BUILD_LINE="$cmd (ok, $((t / 60))m$((t % 60))s)"
    else
      BUILD_LINE="$cmd (FAILED after ${t}s)"; FAIL=1
      if have rustup; then problem "the build failed" "read cargo's error above; rustup fetches the Rust that rust-toolchain.toml names by itself (with a network); then rerun scripts/setup.sh"
      else problem "the build failed" "read cargo's error above; rerun scripts/setup.sh"; fi
    fi
    if [ "$FAIL" = 0 ] && [ "$NATIVE" = 1 ]; then
      say "building the copy tuned for this processor: $ncmd"
      t0=$(date +%s)
      nd=$(cd "$ROOT" && THETA_FEATURES=$FEATURES bash scripts/build-native.sh | tail -1)
      t=$(( $(date +%s) - t0 )); tt="+$((t / 60))m$((t % 60))s"
      if [ -n "$nd" ] && [ "$nd" != "$BIN_DIR" ] && [ -x "$nd/theta" ]; then
        BIN_DIR=$nd; NATIVE_LINE="used: the same answers as the portable build, byte for byte ($tt)"
      else
        NATIVE_LINE="not used: it failed to build or its answers differed (scripts/build-native.sh above); the portable build is used ($tt)"
      fi
    fi
  fi
fi

# The check that matters: a tiny river solve asking for the GPU, and where it really ran.
if [ "$DEPS_ONLY" = 0 ] && [ "$FAIL" = 0 ] && [ "$DRY" = 0 ] && [ "$VERIFY" = 1 ] && [ -n "$FEATURE" ]; then
  args='{"board":"Kh7d2c5s9h","pot":100,"stack":200,"oop_range":"22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+","ip_range":"33+,A5s+,KTs+,QJs,AJo+,KQo","bets":{"river":{"bet":"75"}},"max_iterations":50,"accuracy":0.5,"cache":false,"device":"gpu"}'
  out=$(THETA_TUNE=off "$BIN_DIR/theta" --json call postflop_solve "$args" 2>&1)
  # run.device (followed by run.device_note), not the estimate's device, which says what was asked for.
  dev=$(echo "$out" | grep -oE '"device":"[a-z]+","device_note"' | grep -c '"gpu"')
  kern=$(echo "$out" | grep -oE '"gpu_kernel":"[a-z0-9_-]+"' | head -1 | cut -d'"' -f4)
  note=$(echo "$out" | grep -oE '"device_note":"[^"]*"' | head -1 | cut -d'"' -f4)
  if [ "$dev" -gt 0 ]; then GPU_LINE="ACTIVE: a postflop solve with device gpu ran on the GPU${kern:+ ($kern kernel)}${VK_LINE:+: $VK_LINE}"
  else
    GPU_LINE="NOT ACTIVE: device gpu ran on the CPU${note:+ ($note)}"
    problem "theta's GPU solve fell back to the CPU${note:+: $note}" "${FIX:-see docs/PLATFORMS.md, Setup}"
  fi
fi

# The skill for AI agents: into another program's folder, so only when it is wanted (--skill, or a yes typed here).
SKILL_LINE=
if [ "$DEPS_ONLY" = 0 ] && [ "$FAIL" = 0 ]; then
  if [ "$DRY" = 1 ]; then [ "$SKILL" = 1 ] && SKILL_LINE="would be copied to ~/.claude/skills/theta (dry run)"
  elif [ "$SKILL" = 1 ] || { [ "$YES" = 0 ] && [ -t 0 ] && ask "Do you use an AI agent such as Claude Code? Copy the skill that lets it use Theta (text files) to ~/.claude/skills/theta?"; }; then
    SKILL_LINE=$("$ROOT/scripts/install-skill.sh" --bin "$BIN_DIR" 2>&1) || problem "the skill was not installed" "scripts/install-skill.sh --help"
  fi
fi

# ---------------------------------------------------------------------------------------------------------------
# Summary.
if [ -z "$GPU_LINE" ]; then
  if [ "$WANT_GPU" = 0 ] && [ "$OS" != Darwin ]; then GPU_LINE="none: CPU build ($WHY_FEATURE)"
  elif [ -z "$FEATURE" ] && [ "$DEPS_ONLY" = 0 ]; then GPU_LINE="none: CPU build ($WHY_FEATURE)"
  elif [ -n "$PROBLEM" ]; then GPU_LINE="NOT ACTIVE"
  elif [ "$DRY" = 1 ]; then GPU_LINE="not checked (dry run)"
  elif [ "$DEPS_ONLY" = 1 ]; then GPU_LINE="Vulkan sees ${VK_LINE:-the GPU} (driver ready; no build)"
  else GPU_LINE="not checked (--no-verify)"; fi
fi
echo
echo "theta setup$( [ "$DRY" = 1 ] && echo ' (dry run: nothing was changed)')"
echo "  system     $OS $ARCH${DISTRO:+, $DISTRO}$( [ "$CONTAINER" = 1 ] && echo ', container')"
echo "  cpu        ${CPU:-unknown} (${THREADS:-?} threads)"
echo "  gpu        ${GPU_NAMES:-none found}${NV_VERSION:+ (NVIDIA driver $NV_VERSION)}"
[ "$DEPS_ONLY" = 1 ] || echo "  rust       ${RUST:-not installed}"
echo "  installed  ${INSTALLED:-nothing new}"
[ -n "$SKIPPED" ] && echo "  skipped    $SKIPPED"
[ -n "$VK_LINE" ] && echo "  vulkan     $VK_LINE"
[ -n "$BUILD_LINE" ] && echo "  build      $BUILD_LINE"
[ -n "$BUILD_LINE" ] && [ -n "$NATIVE_LINE" ] && echo "  tuned      $NATIVE_LINE"
echo "  gpu path   $GPU_LINE"
[ -n "$SKILL_LINE" ] && echo "  skill      $SKILL_LINE"
if [ -n "$PROBLEM" ]; then
  echo "  why        $PROBLEM"
  [ -n "$FIX" ] && echo "  fix        $FIX"
fi
if [ -n "$BIN_DIR" ] && [ "$FAIL" = 0 ]; then
  echo "  programs   $BIN_DIR/theta, theta-website, theta-upi"
  echo "  next       $BIN_DIR/theta --help; $BIN_DIR/theta-website (the app at http://127.0.0.1:8787/)"
fi
[ "$FAIL" = 1 ] && exit 1
[ "$DRY" = 1 ] && exit 0
[ "$WANT_GPU" = 1 ] && [ -n "$PROBLEM" ] && exit 3
exit 0
