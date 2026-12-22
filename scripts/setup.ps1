# One-command setup for theta on Windows (macOS, Linux, FreeBSD: scripts/setup.sh): finds the system, the CPU and the
# GPUs, installs what is missing (Rust, the C++ build tools, Microsoft's DirectX shader compiler for the DX12 path),
# picks the cargo features, builds, checks that a solve really runs on the GPU, and prints a one-screen summary.
#
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1             detect, ask before each install, build, verify
#   ... -DryRun        print what it would do, change nothing (no downloads, no installs, no build)
#   ... -Yes           no questions: every install is accepted (CI)
#   ... -Gpu           build the GPU path even without a GPU found (WARP, DX12 on the CPU: CI); -Cpu builds without it
#   ... -Portable      skip the copy tuned for this processor. By default, after the portable build, scripts\build-native.ps1
#                      builds one with -C target-cpu=native and setup uses it only if its answers are byte-identical
#                      (the idea of GTOpen 1.51); release profile only
#   ... -CargoProfile P   cargo profile (default release; CI uses fast-test)
#   ... -NoVerify      skip the GPU solve at the end
#   ... -DepsOnly      the GPU dependencies only (DXC into -DxcDir, default the release folder): no Rust, no build
#
# GPU drivers: on Windows, Vulkan and DirectX 12 come with the GPU's own driver (NVIDIA, AMD, Intel), so nothing is
# installed for them; setup only reports the driver. theta's portable kernel (feature gpu-cubecl, the WGSL kernel gpu-wgpu beside it) uses Vulkan first,
# then DX12. DX12 needs Microsoft's DXC (dxcompiler.dll, dxil.dll): without it wgpu falls back to FXC, which rejects the
# kernel. Setup downloads DXC from Microsoft's official release (github.com/microsoft/DirectXShaderCompiler, v1.8.2502),
# checks the archive's and the DLLs' SHA-256, and puts the two DLLs (and DXC's licence files) next to theta.exe.
# DXC is not part of theta's repository: dxcompiler.dll is under the LLVM / MIT licences, dxil.dll under Microsoft's
# licence, whose "distributable code" clause allows shipping it with an application (NOTICE).
#
# Exit status: 0 done (the GPU path works, or there is no GPU and the CPU build is the right one); 1 a step failed;
# 3 a GPU was found (or -Gpu asked for) but solves cannot use it yet; the summary says why and the fix.
param(
    [switch]$Yes, [switch]$DryRun, [switch]$Gpu, [switch]$Cpu, [switch]$Portable, [switch]$Native, [switch]$NoVerify, [switch]$DepsOnly,
    [string]$CargoProfile = 'release', [string]$DxcDir = ''
)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

# DXC: Microsoft's release archive and the files setup takes from it (SHA-256 checked, 2026-12-19).
$DxcVersion = 'v1.8.2502'
$DxcUrl = 'https://github.com/microsoft/DirectXShaderCompiler/releases/download/v1.8.2502/dxc_2025_02_20.zip'
$DxcZipSha = '70b1913a1bfce4a3e1a5311d16246f4ecdf3a3e613abec8aa529e57668426f85'
$DxcDllSha = @{
    'x64/dxcompiler.dll'   = 'f79943b02f73b621421b58a569fd6ee120d0023fb6bfa23844ecad6b00d6a295'
    'x64/dxil.dll'         = '62736e99aa534a942873f92b881a71b2cb6ad62b8d7481ea7a8ad8e9888a8056'
    'arm64/dxcompiler.dll' = 'add120337487e273af0d649446aa61ff0b90475dc1a31ffb2774e870d4ec6830'
    'arm64/dxil.dll'       = '9b2ad850ea6ee3d621044f739231a22823c8bd759b34a2c34dc2f4c0d450a6a8'
}

$Installed = New-Object System.Collections.Generic.List[string]
$Skipped = New-Object System.Collections.Generic.List[string]
$script:Problem = $null; $script:Fix = $null; $script:Fail = $false
function Say([string]$m) { Write-Host "[setup] $m" }
function Set-Problem([string]$why, [string]$fix) { if (-not $script:Problem) { $script:Problem = $why; $script:Fix = $fix } }
function Ask([string]$q) {
    if ($DryRun) { return $false }
    if ($Yes) { return $true }
    if ([Console]::IsInputRedirected) { Say "$q [no terminal to ask on: skipped; rerun with -Yes to accept]"; return $false }
    $a = Read-Host "[setup] $q [y/N]"
    return $a -match '^(y|yes)$'
}
function Get-Sha256([string]$path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }

# ---------------------------------------------------------------------------------------------------------------
# The system, the CPU, the GPUs.
$os = Get-CimInstance Win32_OperatingSystem
$arch = switch ($env:PROCESSOR_ARCHITECTURE) { 'ARM64' { 'arm64' } 'AMD64' { 'x64' } default { $env:PROCESSOR_ARCHITECTURE } }
$cpus = @(Get-CimInstance Win32_Processor)
$cpuName = ($cpus | Select-Object -First 1).Name.Trim()
$threads = ($cpus | Measure-Object -Property NumberOfLogicalProcessors -Sum).Sum
$gpus = @(Get-CimInstance Win32_VideoController | Where-Object {
        $_.Name -notmatch 'Microsoft Basic|Microsoft Remote|Hyper-V|Parsec|Virtual Display|Citrix|DisplayLink' })
$gpuList = @()
$hasGpu = $false
foreach ($g in $gpus) {
    $pnp = "$($g.PNPDeviceID)"
    $vendor = if ($pnp -match 'VEN_10DE') { 'NVIDIA' } elseif ($pnp -match 'VEN_1002') { 'AMD' } elseif ($pnp -match 'VEN_8086') { 'Intel' } `
        elseif ($pnp -match 'VEN_5143|QCOM') { 'Qualcomm' } else { "$($g.AdapterCompatibility)" }
    $drv = "$($g.DriverVersion)"
    # NVIDIA's own version number is the last five digits of Windows' driver version (32.0.15.9597 -> 595.97).
    if ($vendor -eq 'NVIDIA' -and $drv -match '(\d)\.(\d{4})$') {
        $d = ($drv -replace '\.', ''); $d = $d.Substring($d.Length - 5); $drv = "$drv (NVIDIA $($d.Substring(0,3)).$($d.Substring(3)))"
    }
    $gpuList += "$($g.Name) [$vendor, driver $drv]"
    if ($vendor -in @('NVIDIA', 'AMD', 'Intel', 'Qualcomm')) { $hasGpu = $true }
}
$wantGpu = $hasGpu
if ($Gpu) { $wantGpu = $true }
if ($Cpu) { $wantGpu = $false }
$gpuText = if ($gpuList.Count) { $gpuList -join '; ' } else { 'none found' }
Say "system: Windows $arch ($($os.Caption.Trim()) $($os.Version))"
Say "cpu: $cpuName ($threads threads)"
Say "gpu: $gpuText"

$feature = $null
$whyFeature = if ($Cpu) { '-Cpu' } elseif (-not $wantGpu) { 'no GPU found' } else { '' }
# CubeCL is the GPU kernel off the Mac (the owner 2026-12-20); the WGSL kernel is built beside it until parity.
if ($wantGpu) { $feature = 'gpu-cubecl'; $whyFeature = 'the CubeCL kernel (Vulkan, then DX12)' + $(if (-not $hasGpu) { ', -Gpu without a GPU found' } else { '' }) }
$features = if ($feature) { "theta-cli/$feature,theta-server/$feature,theta-cli/gpu-wgpu,theta-server/gpu-wgpu" } else { '' }
if (-not $DepsOnly) { Say "build: $(if ($feature) { $feature } else { 'CPU only' }) ($whyFeature)" }

$pdir = switch ($CargoProfile) { 'release' { 'release' } 'dev' { 'debug' } default { $CargoProfile } }
$targetRoot = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
$binDir = Join-Path $targetRoot $pdir
if ($DxcDir) { $binDir = $DxcDir }

# ---------------------------------------------------------------------------------------------------------------
# Rust (rustup's official installer, rustup-init.exe) and the MSVC build tools (mimalloc, zstd and QuickJS compile C).
$rustText = $null
function Setup-Rust {
    $cargoHome = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path (Join-Path $cargoHome 'cargo.exe')) -and ($env:Path -notlike "*$cargoHome*")) { $env:Path = "$cargoHome;$env:Path" }
    if (Get-Command cargo -ErrorAction SilentlyContinue) {
        $script:rustText = (& cargo --version) -replace ' \(.*', ''
        Say "rust: $script:rustText"
    }
    else {
        $triple = if ($arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
        $url = "https://static.rust-lang.org/rustup/dist/$triple/rustup-init.exe"
        if ($DryRun) { Say "would download $url (the official rustup installer) and run it: rustup-init.exe -y --profile minimal" }
        elseif (Ask "Rust (cargo) is not installed. Install it with the official rustup installer ($url)?") {
            $exe = Join-Path ([IO.Path]::GetTempPath()) 'rustup-init.exe'
            Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $exe
            $sig = Get-AuthenticodeSignature $exe
            # Run only when validly signed (review 2026-12-20: it used to print a note and run it anyway).
            if ($sig.Status -ne 'Valid') { Remove-Item $exe -ErrorAction SilentlyContinue; Set-Problem "rustup-init.exe is not validly signed ($($sig.Status)): not run" 'install Rust from https://rustup.rs, then rerun scripts\setup.ps1'; $script:Fail = $true; return }
            & $exe -y --profile minimal
            if ($LASTEXITCODE -ne 0) { Set-Problem 'rustup failed' 'see https://rustup.rs'; $script:Fail = $true; return }
            $env:Path = "$cargoHome;$env:Path"
            $script:rustText = ((& cargo --version) -replace ' \(.*', '') + ' (installed by rustup)'
            $Installed.Add('Rust (rustup)')
        }
        else { Set-Problem 'Rust is not installed' 'install it from https://rustup.rs, then rerun scripts\setup.ps1'; $script:Fail = $true; return }
    }
    # The MSVC linker and C compiler.
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vc = $null
    if (Test-Path $vswhere) { $vc = & $vswhere -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath }
    if (-not $vc -and $arch -eq 'arm64' -and (Test-Path $vswhere)) { $vc = & $vswhere -products * -latest -requires Microsoft.VisualStudio.Component.VC.Tools.ARM64 -property installationPath }
    if ($vc) { Say "c++ build tools: $vc" ; return }
    $wg = 'winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
    if ($DryRun) { Say "would install the Visual Studio C++ build tools: $wg" ; return }
    if ((Get-Command winget -ErrorAction SilentlyContinue) -and (Ask "The Visual Studio C++ build tools (the MSVC linker) are missing. Install them ($wg)?")) {
        & winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-package-agreements --accept-source-agreements `
            --override '--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
        if ($LASTEXITCODE -eq 0) { $Installed.Add('Visual Studio C++ build tools') } else { Set-Problem 'the C++ build tools did not install' $wg; $script:Fail = $true }
    }
    else { Set-Problem 'the Visual Studio C++ build tools are missing' "install 'Desktop development with C++' (Visual Studio Build Tools), or: $wg"; $script:Fail = $true }
}

# ---------------------------------------------------------------------------------------------------------------
# DXC next to the binaries.
function Setup-Dxc([string]$dir) {
    $sub = if ($arch -eq 'arm64') { 'arm64' } else { 'x64' }
    $need = @('dxcompiler.dll', 'dxil.dll')
    $have = $true
    foreach ($n in $need) {
        $p = Join-Path $dir $n
        if (-not ((Test-Path $p) -and ((Get-Sha256 $p) -eq $DxcDllSha["$sub/$n"]))) { $have = $false }
    }
    if ($have) { Say "DXC $DxcVersion already next to the binaries ($dir)"; return }
    $src0 = $portableDir
    if ($dir -ne $src0 -and (Test-Path (Join-Path $src0 'dxcompiler.dll')) -and ((Get-Sha256 (Join-Path $src0 'dxcompiler.dll')) -eq $DxcDllSha["$sub/dxcompiler.dll"]) -and -not $DryRun) {
        foreach ($f in @('dxcompiler.dll', 'dxil.dll', 'dxc-LICENSE-MS.txt', 'dxc-LICENSE-MIT.txt', 'dxc-LICENSE-LLVM.txt')) { Copy-Item -Force (Join-Path $src0 $f) (Join-Path $dir $f) }
        Say "DXC $DxcVersion copied next to the tuned binaries ($dir)"; return
    }
    if ($DryRun) { Say "would download DXC $DxcVersion ($DxcUrl), check SHA-256 $DxcZipSha, and copy bin\$sub\dxcompiler.dll, dxil.dll to $dir"; return }
    if (-not (Ask "Download Microsoft's DirectX shader compiler $DxcVersion (dxcompiler.dll, dxil.dll; needed for the DX12 path) into $dir?")) {
        $Skipped.Add('DXC'); Set-Problem 'DXC is not installed: the DX12 path cannot compile the kernel (Vulkan still works)' 'scripts\setup.ps1 -Yes'; return
    }
    $cache = Join-Path $env:LOCALAPPDATA "theta\dxc\$DxcVersion"
    New-Item -ItemType Directory -Force -Path $cache | Out-Null
    $zip = Join-Path $cache 'dxc.zip'
    if (-not ((Test-Path $zip) -and ((Get-Sha256 $zip) -eq $DxcZipSha))) {
        Say "download $DxcUrl"
        $old = $ProgressPreference; $ProgressPreference = 'SilentlyContinue'
        Invoke-WebRequest -UseBasicParsing -Uri $DxcUrl -OutFile $zip
        $ProgressPreference = $old
    }
    if ((Get-Sha256 $zip) -ne $DxcZipSha) { Remove-Item $zip; Set-Problem 'the DXC download does not match its SHA-256' 'rerun scripts\setup.ps1'; return }
    $ex = Join-Path $cache 'x'
    if (Test-Path $ex) { Remove-Item -Recurse -Force $ex }
    Expand-Archive -LiteralPath $zip -DestinationPath $ex
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    foreach ($n in $need) {
        $src = Join-Path $ex "bin\$sub\$n"
        if ((Get-Sha256 $src) -ne $DxcDllSha["$sub/$n"]) { Set-Problem "DXC's $n does not match its SHA-256" 'rerun scripts\setup.ps1'; return }
        Copy-Item -Force $src (Join-Path $dir $n)
    }
    foreach ($l in @('LICENSE-MS.txt', 'LICENSE-MIT.txt', 'LICENSE-LLVM.txt')) { Copy-Item -Force (Join-Path $ex $l) (Join-Path $dir "dxc-$l") }
    Remove-Item -Recurse -Force $ex
    $Installed.Add("DXC $DxcVersion (dxcompiler.dll, dxil.dll in $dir)")
}

# ---------------------------------------------------------------------------------------------------------------
# Run.
if (-not $DepsOnly) { Setup-Rust }

$buildText = $null
$nativeText = $null
$useNative = -not $Portable
if ($useNative -and $CargoProfile -ne 'release') { $useNative = $false; $nativeText = "skipped (-CargoProfile $CargoProfile; the tuned build is release only)" }
if (-not $useNative -and -not $nativeText) { $nativeText = 'skipped (-Portable)' }
$portableDir = $binDir
if (-not $DepsOnly -and -not $script:Fail) {
    $cargoArgs = @('build', '--profile', $CargoProfile, '--locked', '-p', 'theta-cli', '-p', 'theta-server', '-p', 'theta-pio')
    if ($features) { $cargoArgs += @('--features', $features) }
    $cmd = 'cargo ' + ($cargoArgs -join ' ')
    $ncmd = "`$env:THETA_FEATURES='$features'; scripts\build-native.ps1"
    if ($DryRun) {
        Say "would build: $cmd"; $buildText = "$cmd (dry run)"
        if ($useNative) { Say "would build the copy tuned for this processor: $ncmd (used only if its answers are byte-identical)"; $nativeText = "$ncmd (dry run)" }
    }
    else {
        Say "building: $cmd"
        $t0 = Get-Date
        Push-Location $Root
        try {
            $ErrorActionPreference = 'Continue'
            & cargo @cargoArgs 2>&1 | ForEach-Object { Write-Host $_ }
            $ok = ($LASTEXITCODE -eq 0)
            $ErrorActionPreference = 'Stop'
        }
        finally { Pop-Location }
        $secs = [int]((Get-Date) - $t0).TotalSeconds
        if ($ok -and (Test-Path (Join-Path $binDir 'theta.exe'))) { $buildText = "$cmd (ok, $([int][math]::Floor($secs / 60))m$($secs % 60)s)" }
        else { $buildText = "$cmd (FAILED after ${secs}s)"; $script:Fail = $true; Set-Problem 'the build failed' "read cargo's error above; rerun scripts\setup.ps1" }
        if (-not $script:Fail -and $useNative) {
            Say "building the copy tuned for this processor: $ncmd"
            $t0 = Get-Date
            $env:THETA_FEATURES = $features
            $nd = $null
            Push-Location $Root
            try { $out = & (Join-Path $PSScriptRoot 'build-native.ps1'); $nd = "$(@($out)[-1])".Trim() }
            catch { Write-Host $_ }
            finally { Pop-Location; Remove-Item Env:THETA_FEATURES -ErrorAction SilentlyContinue }
            $secs = [int]((Get-Date) - $t0).TotalSeconds
            $tt = "+$([int][math]::Floor($secs / 60))m$($secs % 60)s"
            if ($nd -and ($nd -ne $binDir) -and (Test-Path (Join-Path $nd 'theta.exe'))) {
                $binDir = $nd; $nativeText = "used: the same answers as the portable build, byte for byte ($tt)"
            }
            else { $nativeText = "not used: it failed to build or its answers differed (build-native.ps1 above); the portable build is used ($tt)" }
        }
    }
}

if ($wantGpu -and -not $script:Fail) {
    Setup-Dxc $portableDir
    if ($binDir -ne $portableDir) { Setup-Dxc $binDir }
}

# The check that matters: a tiny river solve asking for the GPU, and where it really ran.
$gpuLine = $null
if (-not $DepsOnly -and -not $script:Fail -and -not $DryRun -and -not $NoVerify -and $feature) {
    $argsFile = Join-Path ([IO.Path]::GetTempPath()) "theta-setup-$PID.json"
    Set-Content -LiteralPath $argsFile -Encoding ascii -Value '{"board":"Kh7d2c5s9h","pot":100,"stack":200,"oop_range":"22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+","ip_range":"33+,A5s+,KTs+,QJs,AJo+,KQo","bets":{"river":{"bet":"75"}},"max_iterations":50,"accuracy":0.5,"cache":false,"device":"gpu"}'
    $env:THETA_TUNE = 'off'
    $ErrorActionPreference = 'Continue'
    $raw = & (Join-Path $binDir 'theta.exe') --json call postflop_solve "@$argsFile" 2>$null
    $ErrorActionPreference = 'Stop'
    Remove-Item Env:THETA_TUNE -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $argsFile -ErrorAction SilentlyContinue
    try { $res = ($raw | Out-String) | ConvertFrom-Json } catch { $res = $null }
    if ($res -and $res.run.device -eq 'gpu') {
        $k = if ($res.run.gpu_kernel) { " ($($res.run.gpu_kernel) kernel)" } else { '' }
        $gpuLine = "ACTIVE: a postflop solve with device gpu ran on the GPU$k"
    }
    else {
        $note = if ($res) { "$($res.run.device_note)" } else { "no answer from theta.exe: $(($raw | Out-String).Trim())" }
        $gpuLine = "NOT ACTIVE: device gpu ran on the CPU ($note)"
        Set-Problem "theta's GPU solve fell back to the CPU: $note" 'update the GPU driver (it carries Vulkan and DX12), rerun scripts\setup.ps1; docs\PLATFORMS.md, Setup'
    }
}

# ---------------------------------------------------------------------------------------------------------------
# Summary.
if (-not $gpuLine) {
    $gpuLine = if (-not $wantGpu) { "none: CPU build ($whyFeature)" } elseif ($script:Problem) { 'NOT ACTIVE' } `
        elseif ($DryRun) { 'not checked (dry run)' } elseif ($DepsOnly) { 'DXC ready (no build)' } else { 'not checked (-NoVerify)' }
}
Write-Host ''
Write-Host "theta setup$(if ($DryRun) { ' (dry run: nothing was changed)' })"
Write-Host "  system     Windows $arch, $($os.Caption.Trim())"
Write-Host "  cpu        $cpuName ($threads threads)"
Write-Host "  gpu        $gpuText"
if (-not $DepsOnly) { Write-Host "  rust       $(if ($script:rustText) { $script:rustText } else { 'not installed' })" }
Write-Host "  installed  $(if ($Installed.Count) { $Installed -join '; ' } else { 'nothing new' })"
if ($Skipped.Count) { Write-Host "  skipped    $($Skipped -join '; ')" }
if ($buildText) { Write-Host "  build      $buildText" }
if ($buildText -and $nativeText) { Write-Host "  tuned      $nativeText" }
Write-Host "  gpu path   $gpuLine"
if ($script:Problem) {
    Write-Host "  why        $script:Problem"
    if ($script:Fix) { Write-Host "  fix        $script:Fix" }
}
if (-not $DepsOnly -and -not $DryRun -and -not $script:Fail) {
    Write-Host "  programs   $binDir\theta.exe, theta-website.exe, theta-upi.exe"
}
if ($script:Fail) { exit 1 }
if ($DryRun) { exit 0 }
if ($wantGpu -and $script:Problem) { exit 3 }
exit 0
