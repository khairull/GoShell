# Build GoShell (Release) dan buat installer .exe per arsitektur.
# Syarat: goshell_core.dll + binding C# sudah dibuat (scripts\build-core-windows.ps1), .NET 9 SDK, Inno Setup 6.7+.
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows-installer.ps1 -Version 0.1.0 [-Arch ARM64,x64]
# Hasil: dist\GoShell-<versi>-Windows-<arch>-Setup.exe
param(
    [string]$Version = "0.7.2",
    # OAuth Client ID Google milik GoShell; default dari env GOSHELL_GOOGLE_CLIENT_ID (kosong = sync nonaktif)
    [string]$GoogleClientId = $env:GOSHELL_GOOGLE_CLIENT_ID,
    # Client secret OAuth tipe Desktop (pasangan client ID); default dari env GOSHELL_GOOGLE_CLIENT_SECRET
    [string]$GoogleClientSecret = $env:GOSHELL_GOOGLE_CLIENT_SECRET,
    [ValidateSet("ARM64", "x64")] [string[]]$Arch = @("ARM64", "x64")
)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$win = Join-Path $root "apps\windows"
$proj = Join-Path $win "GoShell\GoShell.csproj"
$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force $dist | Out-Null
$GoogleClientId = "$GoogleClientId".Trim()

$iscc = @((Get-Command iscc.exe -ErrorAction SilentlyContinue).Source) +
        @(Get-ChildItem "${env:ProgramFiles(x86)}\Inno Setup *\ISCC.exe", "$env:ProgramFiles\Inno Setup *\ISCC.exe",
          "$env:LOCALAPPDATA\Programs\Inno Setup *\ISCC.exe" -ErrorAction SilentlyContinue | ForEach-Object FullName) |
        Where-Object { $_ } | Select-Object -First 1
if (-not $iscc) { throw "ISCC.exe (Inno Setup 6.7+) tidak ditemukan" }

$dotnet = if (Test-Path "$env:LOCALAPPDATA\Microsoft\dotnet\dotnet.exe") { "$env:LOCALAPPDATA\Microsoft\dotnet\dotnet.exe" } else { "dotnet" }
foreach ($a in $Arch) {
    $rid = if ($a -eq "ARM64") { "win-arm64" } else { "win-x64" }
    $out = Join-Path $win "publish\$rid"
    if (Test-Path $out) { Remove-Item $out -Recurse -Force }
    # Jembatan MCP tab Agen AI (wajib ikut di paket)
    & (Join-Path $PSScriptRoot "build-bridge-windows.ps1") -Arch $a
    & $dotnet publish $proj -c Release -p:Platform=$a -r $rid -p:Version=$Version "-p:GoogleClientID=$GoogleClientId" "-p:GoogleClientSecret=$("$GoogleClientSecret".Trim())" -o $out
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish $a gagal" }
    if (-not (Test-Path (Join-Path $out "goshell-bridge.exe"))) { throw "goshell-bridge.exe tidak ikut di publish $a" }

    $innoArch = $a.ToLower()
    & $iscc /Q "/DAppVersion=$Version" "/DArch=$innoArch" "/DSourceDir=$out" "/DOutputDir=$dist" (Join-Path $win "installer\GoShell.iss")
    if ($LASTEXITCODE -ne 0) { throw "iscc $a gagal" }
}
Get-ChildItem $dist -Filter "*-Setup.exe" | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
