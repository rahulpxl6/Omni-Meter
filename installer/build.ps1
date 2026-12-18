# Builds OmniMeter release binaries, optionally Authenticode-signs them, and packages the Inno Setup 6 installer.
param(
    [string]$TargetDir = "target\release-installer",
    [string]$SignThumbprint = $env:OMNIMETER_SIGN_THUMBPRINT,
    [string]$PfxPath = $env:OMNIMETER_PFX_PATH,
    [string]$PfxPassword = $env:OMNIMETER_PFX_PASSWORD,
    [string]$TimestampUrl = $(if ($env:OMNIMETER_TIMESTAMP_URL) { $env:OMNIMETER_TIMESTAMP_URL } else { "http://timestamp.digicert.com" }),
    [switch]$SkipChecks
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$origLocation = Get-Location
$origPath = $env:PATH
$origFxc = $env:GPUI_FXC_PATH
$origBuildDir = $env:CARGO_BUILD_BUILD_DIR

try {
Set-Location $root
$targetPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TargetDir)
$binaryDir = Join-Path $targetPath "release"

$mingw = "$env:LOCALAPPDATA\Programs\Toolchain\mingw64\bin"
if ((Test-Path $mingw) -and ($env:PATH -notlike "*$mingw*")) {
    $env:PATH = "$mingw;$env:PATH"
}
$sdkBin = "$env:LOCALAPPDATA\Programs\Toolchain\sdk-bin"
if ((Test-Path "$sdkBin\fxc.exe") -and ($env:PATH -notlike "*$sdkBin*")) {
    $env:PATH = "$sdkBin;$env:PATH"
    $env:GPUI_FXC_PATH = "$sdkBin\fxc.exe"
}

$cargoRaw = Get-Content -Raw -Path (Join-Path $root "Cargo.toml")
$pkgMatch = [regex]::Match($cargoRaw, '\[workspace\.package\][\s\S]*?^\s*version\s*=\s*"([^"]+)"', [System.Text.RegularExpressions.RegexOptions]::Multiline)
if (-not $pkgMatch.Success) {
    throw "Could not parse [workspace.package] version from Cargo.toml"
}
$version = $pkgMatch.Groups[1].Value
Write-Host "Building OmniMeter $version"

$shouldSign = (-not [string]::IsNullOrWhiteSpace($SignThumbprint)) -or (-not [string]::IsNullOrWhiteSpace($PfxPath))
$signTool = $null
if ($shouldSign) {
    $cmdSign = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($cmdSign) {
        $signTool = $cmdSign.Source
    } else {
        $signTool = @(
            Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending
            Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x86\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending
            Get-ChildItem "$env:LOCALAPPDATA\Programs\Toolchain" -Filter "signtool.exe" -Recurse -ErrorAction SilentlyContinue
        ) | Select-Object -First 1 -ExpandProperty FullName
    }
    if (-not $signTool -or -not (Test-Path $signTool)) {
        throw "Code signing requested, but signtool.exe was not found on PATH or in Windows Kits 10/11 SDK."
    }
    if (-not [string]::IsNullOrWhiteSpace($PfxPath)) {
        $PfxPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PfxPath)
        if (-not (Test-Path $PfxPath)) {
            throw "Certificate file not found: $PfxPath"
        }
    }
    Write-Host "Authenticode signing enabled using $signTool"
}

function Invoke-OmniSign([string]$FilePath) {
    $signArgs = @("sign", "/fd", "SHA256")
    if (-not [string]::IsNullOrWhiteSpace($TimestampUrl)) {
        $signArgs += @("/tr", $TimestampUrl, "/td", "SHA256")
    }
    $signArgs += @("/d", "OmniMeter")
    if (-not [string]::IsNullOrWhiteSpace($SignThumbprint)) {
        $signArgs += @("/sha1", $SignThumbprint.Trim())
    } else {
        $signArgs += @("/f", $PfxPath)
        if (-not [string]::IsNullOrWhiteSpace($PfxPassword)) {
            $signArgs += @("/p", $PfxPassword)
        }
    }
    $signArgs += $FilePath
    & $signTool @signArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Authenticode signing failed for $FilePath"
    }
}

if (-not $SkipChecks) {
    cargo clippy --locked --workspace --all-targets --no-deps -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "Clippy failed" }

    cargo test --locked --workspace
    if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
}

# Keep the working release executables available even while an older copy is running.
$env:CARGO_BUILD_BUILD_DIR = Join-Path $root "target"
cargo build --release --locked --workspace --target-dir $targetPath
if ($LASTEXITCODE -ne 0) { throw "Build failed" }

# Refuse to package Windows binaries lacking embedded Common-Controls v6 manifests or VERSIONINFO.
foreach ($exeName in @("omnimeter.exe", "omnimeter-studio.exe")) {
    $exePath = Join-Path $binaryDir $exeName
    $bytes = [IO.File]::ReadAllBytes($exePath)
    $ascii = [Text.Encoding]::ASCII.GetString($bytes)
    if (-not $ascii.Contains("Microsoft.Windows.Common-Controls") -or -not $ascii.Contains('version="6.0.0.0"') -or -not $ascii.Contains("PerMonitorV2")) {
        throw "Verification failed: $exePath is missing its embedded ComCtl32 v6 application manifest (LoadIconMetric / TaskDialogIndirect will fail)."
    }
}
foreach ($exeName in @("omnimeter.exe", "omnimeter-studio.exe", "omnimeter-service.exe")) {
    $exePath = Join-Path $binaryDir $exeName
    $bytes = [IO.File]::ReadAllBytes($exePath)
    if (-not [Text.Encoding]::Unicode.GetString($bytes).Contains($version)) {
        throw "Verification failed: $exePath is missing embedded VERSIONINFO ($version)."
    }
}
Write-Host "Verified Common-Controls v6 manifest and VERSIONINFO ($version) in all release binaries."

if ($shouldSign) {
    foreach ($exeName in @("omnimeter.exe", "omnimeter-studio.exe", "omnimeter-service.exe")) {
        $exePath = Join-Path $binaryDir $exeName
        Write-Host "Signing $exePath"
        Invoke-OmniSign $exePath
        & $signTool verify /pa $exePath
        if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $exePath" }
    }
}

$outputDir = Join-Path $root "installer\Output"
New-Item -ItemType Directory -Force -Path $outputDir | Out-Null

# Build zero-install portable zip alongside the Inno Setup installer.
$portableName = "OmniMeter-$version-portable-x64"
$portableStage = Join-Path $targetPath "portable-staging\$portableName"
if (Test-Path $portableStage) {
    Remove-Item -Recurse -Force $portableStage
}
New-Item -ItemType Directory -Force -Path $portableStage | Out-Null
foreach ($exeName in @("omnimeter.exe", "omnimeter-studio.exe", "omnimeter-service.exe")) {
    Copy-Item -Path (Join-Path $binaryDir $exeName) -Destination (Join-Path $portableStage $exeName) -Force
}
Copy-Item -Path (Join-Path $root "LICENSE") -Destination (Join-Path $portableStage "LICENSE.txt") -Force
@"
OmniMeter $version Portable (Windows x64)
=========================================

Zero-install portable distribution:
- Run `omnimeter-studio.exe` to open the live dashboard, or `omnimeter.exe --background` to start the tray & taskbar pill agent cleanly.
- By default, configuration and SQLite telemetry history are stored in `%LOCALAPPDATA%\OmniMeter` (matching installed builds).
- To keep configuration & `telemetry.db` strictly beside these executables (e.g. on a USB drive), rename `portable.mode.example` to `portable.mode` (an empty marker file).
- Optional ETW service (`omnimeter-service.exe`): requires Administrator elevation to install as `OmniMeterTelemetry` in `%ProgramFiles%\OmniMeter` for per-app internet separation and Gaming OSD DXGI FPS.
- CLI flags: `--page <overview|activity|hardware|history|diagnostics|designer|settings|screentime|guide>`, `--hud`, `--background`, `--quit-all`.
"@ | Set-Content -Encoding utf8 -Path (Join-Path $portableStage "README-Portable.txt")
"" | Set-Content -Encoding ascii -Path (Join-Path $portableStage "portable.mode.example")

$portableZip = Join-Path $outputDir "$portableName.zip"
if (Test-Path $portableZip) {
    Remove-Item -Force $portableZip
}
Compress-Archive -Path "$portableStage\*" -DestinationPath $portableZip -CompressionLevel Optimal -Force
$portableHash = (Get-FileHash -Path $portableZip -Algorithm SHA256).Hash
"$portableHash *$portableName.zip" | Set-Content -Encoding ascii -Path "$portableZip.sha256"
Write-Host "Portable ZIP SHA256: $portableHash"
Write-Host "Done: installer\Output\$portableName.zip"

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($iscc) {
    $isccArgs = @("/DAppVersion=$version", "/DBinaryDir=$binaryDir")
    if ($shouldSign) {
        $innoSignParts = @("`"$signTool`" sign /fd SHA256")
        if (-not [string]::IsNullOrWhiteSpace($TimestampUrl)) {
            $innoSignParts += "/tr `"$TimestampUrl`" /td SHA256"
        }
        $innoSignParts += "/d `"OmniMeter`""
        if (-not [string]::IsNullOrWhiteSpace($SignThumbprint)) {
            $innoSignParts += "/sha1 $($SignThumbprint.Trim())"
        } else {
            $innoSignParts += "/f `"$PfxPath`""
            if (-not [string]::IsNullOrWhiteSpace($PfxPassword)) {
                $innoSignParts += "/p `"$PfxPassword`""
            }
        }
        $innoSignParts += '$f'
        $isccArgs += "/DSignToolName=omnimeter_sign"
        $isccArgs += "/Somnimeter_sign=$($innoSignParts -join ' ')"
    }
    $isccArgs += "installer\omnimeter.iss"

    & $iscc @isccArgs
    if ($LASTEXITCODE -ne 0) { throw "Installer build failed" }
    $setupOut = Join-Path $root "installer\Output\OmniMeter-Setup-$version.exe"
    if ($shouldSign) {
        & $signTool verify /pa $setupOut
        if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $setupOut" }
    } else {
        Write-Host "Setup built without Authenticode signing."
    }
    $hash = (Get-FileHash -Path $setupOut -Algorithm SHA256).Hash
    $shaPath = "$setupOut.sha256"
    "$hash *OmniMeter-Setup-$version.exe" | Set-Content -Encoding ascii -Path $shaPath
    Write-Host "SHA256: $hash"
    Write-Host "Done: installer\Output\OmniMeter-Setup-$version.exe"
} else {
    Write-Host "Inno Setup 6 not found; release binaries built in $binaryDir\"
}
} finally {
    Set-Location $origLocation
    $env:PATH = $origPath
    $env:GPUI_FXC_PATH = $origFxc
    $env:CARGO_BUILD_BUILD_DIR = $origBuildDir
}
