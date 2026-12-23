# Windows version of build-native.sh: builds theta tuned for this computer's processor next to the
# ordinary build, and uses it only if it gives the same results.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build-native.ps1 [-Fast]
#
# Needs Rust (rustup, MSVC toolchain) and the "Desktop development with C++" build tools (mimalloc and
# QuickJS compile a little C). The ordinary build (target\release\theta.exe, theta-upi.exe,
# theta-website.exe) runs on any x86_64 Windows PC and is what gets shipped; the tuned one
# (target-native\release\) may use instructions only this processor has (AVX2, FMA, AVX-512), so it is
# built here and never copied elsewhere. Prints, as its last line, the directory of the binaries to use.
param([switch]$Fast)
$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
if (-not $env:THETA_DATA_DIR) { $env:THETA_DATA_DIR = Join-Path $Root 'crates\theta-preflop\data' }
if ($Fast) { $env:CARGO_PROFILE_RELEASE_LTO = 'thin' }
$Packages = @('-p', 'theta-cli', '-p', 'theta-pio', '-p', 'theta-server')
# THETA_FEATURES: cargo features for both builds (scripts\setup.ps1 passes theta-cli/gpu-cubecl,theta-server/gpu-cubecl).
if ($env:THETA_FEATURES) { $Packages += @('--features', $env:THETA_FEATURES) }

function Invoke-Cargo([string[]]$CargoArgs) {
    # Cargo reports progress on stderr; Windows PowerShell would otherwise treat that as errors.
    $ErrorActionPreference = "Continue"
    & cargo @CargoArgs 2>&1 | ForEach-Object { [Console]::Error.WriteLine($_) }
    return $LASTEXITCODE -eq 0
}

$PortableDir = if ($env:CARGO_TARGET_DIR) { Join-Path $env:CARGO_TARGET_DIR 'release' } else { Join-Path $Root 'target\release' }
$NativeDir = Join-Path $Root 'target-native\release'

[Console]::Error.WriteLine('Building theta (portable) ...')
if (-not (Invoke-Cargo (@('build', '--release') + $Packages))) { throw 'theta did not build' }

[Console]::Error.WriteLine('Building theta (tuned for this processor) ...')
$savedFlags = $env:RUSTFLAGS; $savedDir = $env:CARGO_TARGET_DIR
# x86_64: no gather / scatter instructions (LLVM tuning features; the instruction set is the same): with AVX-512 the
# native build was twice as slow as x86-64-v3 on an Intel Xeon (Ice Lake) and 4-22 % slower on AMD Zen 4 because of
# them, and as fast without them (results/cpu_x86_2026-12-20; scripts/build-native.sh). `-A warnings` hides rustc's
# note that these two are not Rust features (the portable build above shows the code's own warnings).
$nativeFlags = '-C target-cpu=native'
if ($env:PROCESSOR_ARCHITECTURE -eq 'AMD64') { $nativeFlags += ' -C target-feature=+prefer-no-gather,+prefer-no-scatter -A warnings' }
$env:RUSTFLAGS = (($savedFlags, $nativeFlags) -join ' ').Trim()
$env:CARGO_TARGET_DIR = Join-Path $Root 'target-native'
$tunedBuilt = Invoke-Cargo (@('build', '--release') + $Packages)
$env:RUSTFLAGS = $savedFlags; $env:CARGO_TARGET_DIR = $savedDir
if (-not $tunedBuilt) {
    [Console]::Error.WriteLine('The tuned build failed; using the portable one.')
    Write-Output $PortableDir
    exit 0
}

# Small solves that go through every model, one sampling thread so each run is repeatable:
# chip EV with betting after the flop, ICM, MTT ICM (DE-ICM and HRC's method), FGS.
$Check = Join-Path ([IO.Path]::GetTempPath()) ("theta-check-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $Check | Out-Null
$tree = '{"type":"general","sizes_open_others":"2bb","sizes_open_bu":"2bb","sizes_open_sb":"3bb","sizes_open_bb":"3bb","allowed_flats_per_raise":[0,1,1,0,0],"allow_sb_complete":true}'
$others = '[' + ((1..120 | ForEach-Object { '28.4' }) -join ',') + ']'
$pay = '[' + ((1..60 | ForEach-Object { [math]::Floor(1000 / $_) }) -join ',') + ']'
$mc = '"engine":"monte_carlo","postflop":{"type":"basic"},"threads":1,"seed":3,"iterations":20000'
$six = '"stacks":[20,14,30,9,25,18],"big_blind":1,"small_blind":0.5,"ante":1,"ante_type":"bb_ante_first","tree":' + $tree
$cases = [ordered]@{
    cev     = "{$six,$mc}"
    icm     = "{$six,`"equity`":{`"model`":`"icm`",`"payouts`":[50,30,20]},$mc}"
    mtt_de  = "{$six,`"equity`":{`"model`":`"mtt_icm`",`"payouts`":$pay,`"other_stacks`":$others},$mc}"
    mtt_hrc = "{$six,`"equity`":{`"model`":`"mtt_icm`",`"payouts`":$pay,`"other_stacks`":$others,`"method`":`"hrc`"},`"iterations`":40}"
    fgs     = "{`"stacks`":[30,18,45,12,25],`"big_blind`":1,`"small_blind`":0.5,`"ante`":1,`"ante_type`":`"bb_ante_first`",`"tree`":$tree,`"equity`":{`"model`":`"fgs`",`"payouts`":[50,30,20,10,5],`"depth`":1},`"iterations`":30}"
}

function Invoke-Theta([string]$Exe, [string]$ArgsFile, [string]$OutFile) {
    $p = Start-Process -FilePath $Exe -ArgumentList @('--json', 'call', 'nash', "`"@$ArgsFile`"") `
        -RedirectStandardOutput $OutFile -RedirectStandardError "$OutFile.err" -NoNewWindow -Wait -PassThru
    return $p.ExitCode -eq 0
}

function Invoke-Upi([string]$Exe, [string]$Script, [string]$OutFile) {
    $p = Start-Process -FilePath $Exe -RedirectStandardInput $Script `
        -RedirectStandardOutput $OutFile -RedirectStandardError "$OutFile.err" -NoNewWindow -Wait -PassThru
    return $p.ExitCode -eq 0
}

$same = $true
try {
    foreach ($name in $cases.Keys) {
        $argsFile = Join-Path $Check "$name.json"
        # ASCII: no byte-order mark in front of the JSON.
        [IO.File]::WriteAllText($argsFile, $cases[$name], [Text.Encoding]::ASCII)
        $a = Join-Path $Check "$name.portable"; $b = Join-Path $Check "$name.native"
        $ok = (Invoke-Theta (Join-Path $PortableDir 'theta.exe') $argsFile $a) -and (Invoke-Theta (Join-Path $NativeDir 'theta.exe') $argsFile $b)
        $ok = $ok -and ((Get-FileHash $a).Hash -eq (Get-FileHash $b).Hash) -and (Select-String -Path $a -Pattern '"ev"' -Quiet)
        if ($ok) { [Console]::Error.WriteLine("  check ${name}: same results") }
        else { [Console]::Error.WriteLine("  check ${name}: DIFFERENT results"); $same = $false }
    }
    # An exact postflop solve through theta-upi; lines with timings are left out of the comparison.
    $upi = Join-Path $Root 'tools\upi-harness\scripts\river_polar.upi'
    if (Test-Path $upi) {
        $a = Join-Path $Check 'upi.portable'; $b = Join-Path $Check 'upi.native'
        $ok = (Invoke-Upi (Join-Path $PortableDir 'theta-upi.exe') $upi $a) -and (Invoke-Upi (Join-Path $NativeDir 'theta-upi.exe') $upi $b)
        $skip = 'time|second|ms\b|speed'
        $ok = $ok -and ((Get-Item $a).Length -gt 0) -and `
            (-not (Compare-Object (Get-Content $a | Where-Object { $_ -notmatch $skip }) (Get-Content $b | Where-Object { $_ -notmatch $skip })))
        if ($ok) { [Console]::Error.WriteLine('  check postflop: same results') }
        else { [Console]::Error.WriteLine('  check postflop: DIFFERENT results'); $same = $false }
    }
} finally {
    Remove-Item -Recurse -Force $Check -ErrorAction SilentlyContinue
}

if ($same) {
    [Console]::Error.WriteLine('The tuned build gives the same results; using it.')
    Write-Output $NativeDir
} else {
    [Console]::Error.WriteLine('The tuned build does not give the same results here; using the portable one.')
    Write-Output $PortableDir
}
