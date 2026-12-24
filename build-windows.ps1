# Build portable Windows release (Rust GNU + MinGW toolchain)
# Usage: powershell -ExecutionPolicy Bypass -File build-windows.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
$mingwCandidates = @("C:\tools\mingw64\bin", "C:\msys64\mingw64\bin", "C:\mingw64\bin")
$mingwBin = $null
foreach ($c in $mingwCandidates) {
    if (Test-Path (Join-Path $c "g++.exe")) { $mingwBin = $c; break }
}
if (-not $mingwBin) {
    $gpp = Get-Command g++.exe -ErrorAction SilentlyContinue
    if ($gpp) { $mingwBin = Split-Path -Parent $gpp.Source }
}
if (-not $mingwBin) {
    throw "未找到 MinGW g++（winlibs / MSYS2 mingw64），请先安装或将路径加入 PATH。"
}

$env:Path = "$mingwBin;$cargoBin;" + $env:Path
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-gnu"
if (-not (Test-Path (Join-Path $mingwBin "nasm.exe"))) { $env:OPENH264_NO_ASM = "1" }
if (Test-Path (Join-Path $mingwBin "windres.exe")) { $env:WINDRES = Join-Path $mingwBin "windres.exe" }

Write-Host "Using rustc: $(& rustc --version)"
Write-Host "Using g++: $(& g++ --version | Select-Object -First 1)"

powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root "scripts\fetch-vendor.ps1")
cargo test --target x86_64-pc-windows-gnu
if ($LASTEXITCODE -ne 0) { throw "cargo test 失败" }
cargo build --release --target x86_64-pc-windows-gnu
if ($LASTEXITCODE -ne 0) { throw "cargo build 失败" }

powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root "scripts\package-windows.ps1") -MingwBin $mingwBin
