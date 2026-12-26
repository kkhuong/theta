#!/bin/bash
# Mesa's software Vulkan driver (lavapipe) and the Vulkan loader on a GitHub Windows runner, for gpu.yml's
# `gpu cubecl windows-lavapipe` jobs (Git Bash; results/vulkan_windows_2026-12-25). Two downloads, each pinned by version
# and SHA-256; a hash that differs stops the job.
#
#   scripts/ci-lavapipe-windows.sh [DIR]              fetch, check, register, print what Vulkan sees
#   scripts/ci-lavapipe-windows.sh --fetch-only DIR   the downloads and their hashes only (any OS with 7z)
#
# - The driver: mesa3d-25.2.8-release-msvc.7z from github.com/pal1000/mesa-dist-win, built by that project's maintainer. Mesa
#   itself publishes no binaries (docs.mesa3d.org/precompiled.html); wgpu's own CI takes its lavapipe from the same place. The
#   version is Ubuntu 24.04's on the linux-lavapipe job, so that job is the control: another answer here is not another Mesa.
#   (Not the same LLVM: 21.1.7 here, 20.1.2 there.)
# - The loader (vulkan-1.dll) and vulkaninfo: LunarG's runtime components, sdk.lunarg.com, the hash from vulkan.lunarg.com/sdk/files.json.
set -euo pipefail
MESA=25.2.8
MESA_SHA=e47cfe0be35f0c40c3d488c0e965d10656154ed55cfdfe4f4d79d4395672dc02
LOADER=1.4.370.0
LOADER_SHA=c6da9e9a9cd77302e93fa4d1c5e1bbe7587abad80108d5dbebebe0d9ee9dd82f

fetch_only=0
[ "${1:-}" = --fetch-only ] && { fetch_only=1; shift; }
dir=${1:-$RUNNER_TEMP/lavapipe}
command -v cygpath > /dev/null && dir=$(cygpath -u "$dir")
mkdir -p "$dir"
cd "$dir"

get() { # FILE SHA URL
  curl -fsSL --retry 5 --retry-delay 5 --retry-all-errors -o "$1" "$3"
  local got; got=$(sha256sum < "$1" | cut -d' ' -f1)
  [ "$got" = "$2" ] || { echo "$3: SHA-256 $got, expected $2" >&2; exit 1; }
  echo "$1: SHA-256 as pinned ($3)"
}
get mesa.7z "$MESA_SHA" "https://github.com/pal1000/mesa-dist-win/releases/download/$MESA/mesa3d-$MESA-release-msvc.7z"
get loader.zip "$LOADER_SHA" "https://sdk.lunarg.com/sdk/download/$LOADER/windows/vulkan-runtime-components.zip"
7z e -y mesa.7z x64/vulkan_lvp.dll x64/lvp_icd.x86_64.json > /dev/null
7z e -y loader.zip "VulkanRT-X64-$LOADER-Components/x64/vulkan-1.dll" "VulkanRT-X64-$LOADER-Components/x64/vulkaninfo.exe" > /dev/null
rm mesa.7z loader.zip
# 7z ends well when a name is not in the archive: look.
for f in vulkan_lvp.dll lvp_icd.x86_64.json vulkan-1.dll vulkaninfo.exe; do [ -s "$f" ] || { echo "$f was not in its archive" >&2; exit 1; }; done
ls -l
cat lvp_icd.x86_64.json; echo
[ "$fetch_only" = 0 ] || exit 0

# Git Bash turns arguments that look like Unix paths (/v, /t) into Windows ones.
export MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'
key='HKLM\SOFTWARE\Khronos\Vulkan\Drivers'
echo "== before: the machine"
powershell -NoProfile -Command 'Get-CimInstance Win32_VideoController | Format-List Name,DriverVersion,PNPDeviceID; Get-CimInstance Win32_ComputerSystem | Format-List NumberOfLogicalProcessors,TotalPhysicalMemory' || true
reg query "$key" /reg:64 2>&1 || true
ls -l /c/Windows/System32/vulkan-1.dll 2>&1 || true # one there would be loaded before the one on the PATH
whoami /groups | grep -i 'mandatory' || true

# The registry as well as VK_DRIVER_FILES: the loader ignores its environment variables in an elevated process, and the runner's
# processes may be elevated.
icd=$(cygpath -w "$dir/lvp_icd.x86_64.json")
reg add "$key" /v "$icd" /t REG_DWORD /d 0 /f /reg:64
export VK_DRIVER_FILES=$icd
echo "VK_DRIVER_FILES=$icd" >> "$GITHUB_ENV"
cygpath -w "$dir" >> "$GITHUB_PATH"
export PATH="$dir:$PATH"

# For reading only: Theta's own test (gpu_cubecl_the_adapters_and_the_device) decides whether the job goes on.
echo "== the loader's own words"
VK_LOADER_DEBUG=error,warn,info,driver timeout 60 ./vulkaninfo.exe --summary < /dev/null > info.txt 2> loader.txt || echo "vulkaninfo ended with $?"
head -60 loader.txt
echo "== vulkaninfo --summary"
cat info.txt
