# Build goshell-bridge.exe (jembatan MCP tab Agen AI) per arsitektur Windows.
# Hasil: bridge\target\<triple>\release\goshell-bridge.exe — diambil GoShell.csproj sesuai -p:Platform.
# Dipanggil otomatis oleh build-windows-installer.ps1 dan build-windows-store.ps1.
#   powershell -ExecutionPolicy Bypass -File scripts\build-bridge-windows.ps1 [-Arch x64,ARM64]
param(
    [ValidateSet("ARM64", "x64")] [string[]]$Arch = @("x64", "ARM64")
)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$crate = Join-Path $root "bridge"
foreach ($a in $Arch) {
    $triple = if ($a -eq "ARM64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
    & cargo build --release --manifest-path (Join-Path $crate "Cargo.toml") --target $triple
    if ($LASTEXITCODE -ne 0) { throw "cargo build goshell-bridge $a gagal (rustup target add $triple?)" }
    $exe = Join-Path $crate "target\$triple\release\goshell-bridge.exe"
    if (-not (Test-Path $exe)) { throw "goshell-bridge.exe $a tidak ditemukan di $exe" }
    "{0}  {1:N0} KB" -f $exe, ((Get-Item $exe).Length / 1KB)
}
