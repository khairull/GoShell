# Build GoShell versi Microsoft Store: paket MSIX per arsitektur lalu digabung jadi .msixbundle untuk diunggah
# ke Partner Center (GoShell SSH Client). Paket TIDAK ditandatangani: Microsoft menandatanganinya saat terbit.
# Syarat: goshell_core.dll terbaru (scripts\build-core-windows.ps1), .NET 10 SDK.
#   powershell -ExecutionPolicy Bypass -File scripts\build-windows-store.ps1 -Version 0.7.7 [-Arch x64,ARM64]
# Hasil: dist\GoShell-<versi>-Store.msixbundle
param(
    [Parameter(Mandatory = $true)] [string]$Version,
    # Login Google: sama dengan build installer (env GOSHELL_GOOGLE_CLIENT_ID / GOSHELL_GOOGLE_CLIENT_SECRET)
    [string]$GoogleClientId = $env:GOSHELL_GOOGLE_CLIENT_ID,
    [string]$GoogleClientSecret = $env:GOSHELL_GOOGLE_CLIENT_SECRET,
    [ValidateSet("ARM64", "x64")] [string[]]$Arch = @("x64", "ARM64")
)
$ErrorActionPreference = "Continue"
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Versi harus x.y.z (Store memakai x.y.z.0)" }
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root "apps\windows\GoShell"
$proj = Join-Path $app "GoShell.csproj"
$manifest = Join-Path $app "Package.appxmanifest"
$dist = Join-Path $root "dist"
$stage = Join-Path $dist "store-$Version"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null

# Versi paket = versi aplikasi + ".0" (revisi wajib 0 untuk Store)
$xml = [IO.File]::ReadAllText($manifest, [Text.Encoding]::UTF8)
$xml = [regex]::Replace($xml, '(<Identity[^>]*\sVersion=")[^"]*(")', "`${1}$Version.0`${2}")
[IO.File]::WriteAllText($manifest, $xml, (New-Object Text.UTF8Encoding($false)))

$dotnet = if (Test-Path "$env:LOCALAPPDATA\Microsoft\dotnet\dotnet.exe") { "$env:LOCALAPPDATA\Microsoft\dotnet\dotnet.exe" } else { "dotnet" }
if (-not $env:DOTNET_ROOT -and (Test-Path "$env:LOCALAPPDATA\Microsoft\dotnet")) { $env:DOTNET_ROOT = "$env:LOCALAPPDATA\Microsoft\dotnet" }
foreach ($a in $Arch) {
    $rid = if ($a -eq "ARM64") { "win-arm64" } else { "win-x64" }
    $pkgDir = Join-Path $app "bin\$a\Release\net10.0-windows10.0.22621.0\$rid\AppPackages"
    if (Test-Path $pkgDir) { Remove-Item $pkgDir -Recurse -Force }
    # Jembatan MCP tab Agen AI (wajib ikut di paket)
    & (Join-Path $PSScriptRoot "build-bridge-windows.ps1") -Arch $a
    & $dotnet publish $proj -c Release -p:Platform=$a -r $rid -p:StoreBuild=true -p:Version=$Version `
        "-p:GoogleClientID=$("$GoogleClientId".Trim())" "-p:GoogleClientSecret=$("$GoogleClientSecret".Trim())" `
        -o (Join-Path $root "apps\windows\publish\store-$rid")
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish Store $a gagal" }
    if (-not (Test-Path (Join-Path $root "apps\windows\publish\store-$rid\goshell-bridge.exe"))) { throw "goshell-bridge.exe tidak ikut di publish Store $a" }
    $msix = Get-ChildItem $pkgDir -Recurse -Filter "*_$Version.0_*.msix" | Select-Object -First 1
    if (-not $msix) { throw "Paket MSIX $a tidak ditemukan di $pkgDir" }
    Copy-Item $msix.FullName (Join-Path $stage "GoShell_$($Version).0_$($a.ToLower()).msix") -Force
}

# Gabungkan semua arsitektur ke satu bundle
$makeappx = Get-ChildItem "$env:USERPROFILE\.nuget\packages\microsoft.windows.sdk.buildtools" -Recurse -Filter makeappx.exe -ErrorAction SilentlyContinue |
    Where-Object FullName -match '\\x64\\' | Sort-Object FullName | Select-Object -Last 1
if (-not $makeappx) { throw "makeappx.exe tidak ditemukan (paket NuGet Microsoft.Windows.SDK.BuildTools)" }
$bundle = Join-Path $dist "GoShell-$Version-Store.msixbundle"
& $makeappx.FullName bundle /o /d $stage /bv "$Version.0" /p $bundle | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makeappx bundle gagal" }
Get-Item $bundle | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
