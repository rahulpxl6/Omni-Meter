# Builds OmniMeter release binaries and Inno Setup 6 installer.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$mingw = "$env:LOCALAPPDATA\Programs\Toolchain\mingw64\bin"
if ((Test-Path $mingw) -and ($env:PATH -notlike "*$mingw*")) {
    $env:PATH = "$mingw;$env:PATH"
}
$sdkBin = "$env:LOCALAPPDATA\Programs\Toolchain\sdk-bin"
if ((Test-Path "$sdkBin\fxc.exe") -and ($env:PATH -notlike "*$sdkBin*")) {
    $env:PATH = "$sdkBin;$env:PATH"
    $env:GPUI_FXC_PATH = "$sdkBin\fxc.exe"
}

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
Write-Host "Building OmniMeter $version"

cargo test --locked --workspace
if ($LASTEXITCODE -ne 0) { throw "Tests failed" }
cargo build --release --locked --workspace
if ($LASTEXITCODE -ne 0) { throw "Build failed" }

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1

if ($iscc) {
    & $iscc "/DAppVersion=$version" "installer\omnimeter.iss"
    if ($LASTEXITCODE -ne 0) { throw "Installer build failed" }
    Write-Host "Done: installer\Output\OmniMeter-Setup-$version.exe"
} else {
    Write-Host "Inno Setup 6 not found; release binaries built in target\release\"
}
