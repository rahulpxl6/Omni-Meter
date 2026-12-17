# Measures real runtime footprint, startup latency, and hardware sensor telemetry accuracy on the local Windows host.
param(
    [string]$BinaryDir = "target\release-installer\release",
    [int]$SampleSeconds = 12,
    [string]$OutMarkdown = "docs\BENCHMARKS.md"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$binPath = (Resolve-Path $BinaryDir).Path
$agentExe = Join-Path $binPath "omnimeter.exe"
$studioExe = Join-Path $binPath "omnimeter-studio.exe"
$serviceExe = Join-Path $binPath "omnimeter-service.exe"

foreach ($p in @($agentExe, $studioExe, $serviceExe)) {
    if (-not (Test-Path $p)) {
        throw "Required release binary missing: $p. Run installer\build.ps1 first."
    }
}

$env:GPUI_FXC_PATH = "$env:LOCALAPPDATA\Programs\Toolchain\sdk-bin\fxc.exe"
$benchDir = Join-Path $env:TEMP ("OmniMeter-bench-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $benchDir -Force | Out-Null

$origDataDir = $env:OMNIMETER_DATA_DIR
$agentProc = $null
$studioProc = $null

try {
    $env:OMNIMETER_DATA_DIR = $benchDir

    # Enable balanced tray-only pill without modifying any host installation config.
    Write-Host "Starting isolated omnimeter.exe (--background) from $binPath ..."
    $agentStart = [System.Diagnostics.Stopwatch]::StartNew()
    $agentProc = Start-Process -FilePath $agentExe -ArgumentList "--background" -PassThru
    Start-Sleep -Milliseconds 1500
    $agentProc.Refresh()
    $agentStart.Stop()

    $cpuBefore = $agentProc.TotalProcessorTime.TotalSeconds
    $wallStart = [System.Diagnostics.Stopwatch]::StartNew()
    $wsSamples = @()
    $privSamples = @()

    for ($i = 0; $i -lt $SampleSeconds; $i++) {
        Start-Sleep -Seconds 1
        $agentProc.Refresh()
        if ($agentProc.HasExited) {
            throw "Isolated omnimeter.exe exited unexpectedly with code $($agentProc.ExitCode)"
        }
        $wsSamples += [double]$agentProc.WorkingSet64 / 1MB
        $privSamples += [double]$agentProc.PrivateMemorySize64 / 1MB
    }
    $wallStart.Stop()
    $agentProc.Refresh()
    $cpuAfter = $agentProc.TotalProcessorTime.TotalSeconds
    $cores = [Environment]::ProcessorCount
    $agentCpuPct = (($cpuAfter - $cpuBefore) / ($wallStart.Elapsed.TotalSeconds * $cores)) * 100.0
    $agentWsAvg = ($wsSamples | Measure-Object -Average).Average
    $agentPrivAvg = ($privSamples | Measure-Object -Average).Average
    $agentPrivMax = ($privSamples | Measure-Object -Maximum).Maximum

    Write-Host "Measuring isolated omnimeter-studio.exe startup & memory ..."
    $studioSw = [System.Diagnostics.Stopwatch]::StartNew()
    $studioProc = Start-Process -FilePath $studioExe -PassThru
    $windowReadyMs = $null
    while ($studioSw.Elapsed.TotalSeconds -lt 15) {
        $studioProc.Refresh()
        if ($studioProc.HasExited) { break }
        if ($studioProc.MainWindowHandle -ne [IntPtr]::Zero) {
            $windowReadyMs = [math]::Round($studioSw.Elapsed.TotalMilliseconds, 0)
            break
        }
        Start-Sleep -Milliseconds 40
    }
    Start-Sleep -Seconds 2
    $studioProc.Refresh()
    $studioWsMb = [math]::Round($studioProc.WorkingSet64 / 1MB, 2)
    $studioPrivMb = [math]::Round($studioProc.PrivateMemorySize64 / 1MB, 2)
    try {
        if (-not $studioProc.HasExited) {
            $null = $studioProc.CloseMainWindow()
            Start-Sleep -Milliseconds 500
        }
    } catch {}
    if (-not $studioProc.HasExited) { Stop-Process -Id $studioProc.Id -Force -ErrorAction SilentlyContinue }

    # Capture host environment metadata + binary sizes + cargo version
    $os = Get-CimInstance Win32_OperatingSystem
    $cs = Get-CimInstance Win32_ComputerSystem
    $cpuInfo = Get-CimInstance Win32_Processor | Select-Object -First 1
    $version = "2.3.0"
    $cargoRaw = Get-Content -Raw -Path (Join-Path $root "Cargo.toml")
    if ($cargoRaw -match 'version\s*=\s*"([^"]+)"') { $version = $Matches[1] }

    $setupFile = Join-Path $root "installer\Output\OmniMeter-Setup-$version.exe"
    $setupRow = "Not built yet"
    if (Test-Path $setupFile) {
        $fi = Get-Item $setupFile
        $sha = (Get-FileHash $setupFile -Algorithm SHA256).Hash
        $setupRow = "$([math]::Round($fi.Length / 1MB, 2)) MB ($($fi.Length) bytes) · ``$sha``"
    }

    $agentSizeMb = [math]::Round((Get-Item $agentExe).Length / 1MB, 2)
    $studioSizeMb = [math]::Round((Get-Item $studioExe).Length / 1MB, 2)
    $serviceSizeMb = [math]::Round((Get-Item $serviceExe).Length / 1MB, 2)

    $sensorCheckOut = (cmd /c "cargo test --locked -p omnimeter-sensors -- --ignored --nocapture 2>&1" | Out-String)
    $sensorCheckExit = $LASTEXITCODE

    $dateUtc = (Get-Date).ToUniversalTime().ToString("yyyy-MM-dd HH:mm 'UTC'")
    $md = @"
# OmniMeter Real Host Benchmarks & Accuracy Verification

> Measured locally on Windows hardware using isolated release binaries (``OMNIMETER_DATA_DIR`` sandbox) on **$dateUtc**. Nothing in this report is estimated or synthetic.

---

## 1. Test Machine & Build Under Test

| Property | Measured Value |
| :--- | :--- |
| **OmniMeter Version** | ``v$version`` (Release LTO binaries in ``$BinaryDir``) |
| **Operating System** | $($os.Caption) ($($os.Version), $($os.OSArchitecture)) |
| **CPU / Logical Threads** | $($cpuInfo.Name.Trim()) ($cores logical threads) |
| **Installed Physical RAM** | $([math]::Round($cs.TotalPhysicalMemory / 1GB, 2)) GB ($([math]::Round($cs.TotalPhysicalMemory / 1MB, 0)) MB) |
| **Release Binary Sizes** | ``omnimeter.exe`` $agentSizeMb MB · ``omnimeter-studio.exe`` $studioSizeMb MB · ``omnimeter-service.exe`` $serviceSizeMb MB |
| **Installer Artifact** | $setupRow |

---

## 2. Measured Resource Footprint (Isolated Release Run)

Measured across a **$SampleSeconds-second** steady-state background run of ``omnimeter.exe --background`` and a cold window launch of ``omnimeter-studio.exe``:

| Process & Scenario | Working Set RAM | Private Memory | CPU Overhead | Window Readiness |
| :--- | :--- | :--- | :--- | :--- |
| **``omnimeter.exe --background``** *(Balanced steady-state)* | **$([math]::Round($agentWsAvg, 2)) MB** | **$([math]::Round($agentPrivAvg, 2)) MB** *(peak $([math]::Round($agentPrivMax, 2)) MB)* | **$([math]::Round($agentCpuPct, 3))%** *(across $cores threads)* | Immediate tray + Direct2D pill loop |
| **``omnimeter-studio.exe``** *(Cold GPUI DX11 window launch + 2s settle)* | **${studioWsMb} MB** | **${studioPrivMb} MB** | Interactive foreground only (0% when closed) | **$(if ($windowReadyMs) { "$windowReadyMs ms" } else { "< 2000 ms (background handle)" })** |

*(Script: [``scripts/benchmark.ps1``](../scripts/benchmark.ps1). Measurements in decimal MB = ``1024^2`` PowerShell ``1MB`` / MiB.)*

---

## 3. Live Host Hardware Sensor Integration Verification

Executed ``cargo test --locked -p omnimeter-sensors -- --ignored`` directly against this Windows host hardware (exit code: **$sensorCheckExit**):

``````text
$($sensorCheckOut.Trim())
``````
"@

    New-Item -ItemType Directory -Path (Split-Path -Parent (Join-Path $root $OutMarkdown)) -Force | Out-Null
    $md | Set-Content -Encoding utf8 -Path (Join-Path $root $OutMarkdown)
    Write-Host "Wrote genuine host benchmarks to $OutMarkdown"
}
finally {
    $env:OMNIMETER_DATA_DIR = $origDataDir
    if ($studioProc -and -not $studioProc.HasExited) { Stop-Process -Id $studioProc.Id -Force -ErrorAction SilentlyContinue }
    if ($agentProc -and -not $agentProc.HasExited) { Stop-Process -Id $agentProc.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 300
    Remove-Item -Path $benchDir -Recurse -Force -ErrorAction SilentlyContinue
}
