param([switch]$RemoveData)
$ErrorActionPreference = "SilentlyContinue"

# Close only our own HandShakerRust.exe (never touch Smartisan HandShaker.exe)
$installDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Get-CimInstance Win32_Process -Filter "Name = 'HandShakerRust.exe'" | Where-Object { $_.ExecutablePath -eq (Join-Path $installDir "HandShakerRust.exe") } | ForEach-Object {
    Stop-Process -Id $_.ProcessId -Force
}
Start-Sleep -Milliseconds 500

$desktop = [Environment]::GetFolderPath('Desktop')
$startMenu = [Environment]::GetFolderPath('StartMenu')
$lnkDesktop = Join-Path $desktop "HandShakerRust.lnk"
$smDir = Join-Path $startMenu "Programs\HandShakerRust"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\HandShakerRust"

if (Test-Path -LiteralPath $lnkDesktop) { Remove-Item -LiteralPath $lnkDesktop -Force }
if (Test-Path -LiteralPath $smDir) { Remove-Item -LiteralPath $smDir -Recurse -Force }
if (Test-Path -LiteralPath $uninstallKey) { Remove-Item -LiteralPath $uninstallKey -Recurse -Force }

if ($RemoveData) {
    $dataDir = Join-Path $env:LOCALAPPDATA "HandShakerRust"
    if (Test-Path -LiteralPath $dataDir) { Remove-Item -LiteralPath $dataDir -Recurse -Force }
}

# Remove install directory after this script exits (deferred self-clean)
$targetFull = [System.IO.Path]::GetFullPath($installDir)
$expectedParent = [System.IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA "Programs"))
if ($targetFull.StartsWith($expectedParent, [System.StringComparison]::OrdinalIgnoreCase) -and $targetFull -ne $expectedParent) {
    $cmd = "ping 127.0.0.1 -n 3 >nul & rd /s /q `"$targetFull`""
    Start-Process -FilePath "cmd.exe" -ArgumentList "/c $cmd" -WindowStyle Hidden
}
