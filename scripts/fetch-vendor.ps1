# Fetch pinned third-party binaries required at compile time.
# - Google Android SDK Platform-Tools 37.0.4 (official Google download URL, SHA-256 verified)
# - Genymobile scrcpy-server 5.2 (official GitHub release URL, Apache-2.0, SHA-256 verified)
# Downloaded files are placed under vendor/ and embedded into the executable via include_bytes!.
# They are intentionally NOT committed to git.

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$vendorDir = Join-Path $root "vendor"
$ptDir = Join-Path $vendorDir "platform-tools"
New-Item -ItemType Directory -Path $ptDir -Force | Out-Null

$PtUrl = "https://dl.google.com/android/repository/platform-tools_r37.0.4-win.zip"
$PtZipSha256 = "03970b47fa3fa4115287c1ed1a47226bbee4d7af467abf42b31ddcdbac02722a"

$ScrcpyUrl = "https://github.com/Genymobile/scrcpy/releases/download/v5.2/scrcpy-server-v5.2"
$ScrcpySha256 = "24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56"

function Assert-Sha256 {
    param([string]$Path, [string]$Expected)
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "文件不存在，无法校验 SHA-256: $Path"
    }
    $actual = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $Expected.ToLowerInvariant()) {
        throw "SHA-256 校验失败: $Path`n  期望: $Expected`n  实际: $actual"
    }
}

$tempRoot = [System.IO.Path]::GetTempPath()
$workDir = Join-Path $tempRoot ("handshaker-vendor-" + [Guid]::NewGuid().ToString("N"))

try {
    $needPt = $false
    foreach ($f in @("adb.exe", "AdbWinApi.dll", "AdbWinUsbApi.dll")) {
        if (-not (Test-Path -LiteralPath (Join-Path $ptDir $f))) { $needPt = $true }
    }
    if ($needPt) {
        New-Item -ItemType Directory -Path $workDir -Force | Out-Null
        $zipPath = Join-Path $workDir "platform-tools.zip"
        Write-Host "下载官方 platform-tools 37.0.4 ..."
        Invoke-WebRequest -Uri $PtUrl -OutFile $zipPath -UseBasicParsing -TimeoutSec 300
        Assert-Sha256 -Path $zipPath -Expected $PtZipSha256
        $extractDir = Join-Path $workDir "pt"
        Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
        foreach ($f in @("adb.exe", "AdbWinApi.dll", "AdbWinUsbApi.dll")) {
            Copy-Item -LiteralPath (Join-Path $extractDir "platform-tools\$f") -Destination (Join-Path $ptDir $f) -Force
        }
        Write-Host "platform-tools 已就绪（SHA-256 校验通过）"
    } else {
        Write-Host "platform-tools 已存在，跳过下载"
    }

    $scrcpyDest = Join-Path $vendorDir "scrcpy-server-v5.2"
    $scrcpyOk = $false
    if (Test-Path -LiteralPath $scrcpyDest) {
        $h = (Get-FileHash -LiteralPath $scrcpyDest -Algorithm SHA256).Hash
        if ($h.ToLowerInvariant() -eq $ScrcpySha256) { $scrcpyOk = $true }
    }
    if (-not $scrcpyOk) {
        New-Item -ItemType Directory -Path $workDir -Force | Out-Null
        $tmpSc = Join-Path $workDir "scrcpy-server-v5.2"
        Write-Host "下载官方 scrcpy-server v5.2 ..."
        Invoke-WebRequest -Uri $ScrcpyUrl -OutFile $tmpSc -UseBasicParsing -TimeoutSec 300
        Assert-Sha256 -Path $tmpSc -Expected $ScrcpySha256
        Copy-Item -LiteralPath $tmpSc -Destination $scrcpyDest -Force
        Write-Host "scrcpy-server 已就绪（SHA-256 校验通过）"
    } else {
        Write-Host "scrcpy-server 已存在且哈希匹配，跳过下载"
    }
}
finally {
    if ($workDir.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase) -and (Test-Path -LiteralPath $workDir)) {
        Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
