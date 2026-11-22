# Build goshell-core untuk Android (arm64-v8a + x86_64) dan buat binding Kotlin.
# Jalankan: powershell -ExecutionPolicy Bypass -File scripts\build-core-android.ps1 [-Release] [-Abi arm64-v8a,x86_64]
# Prasyarat: rustup target aarch64-linux-android x86_64-linux-android, cargo-ndk, Android NDK.
param(
    [switch]$Release,
    [string[]]$Abi = @("arm64-v8a", "x86_64"),
    [int]$MinSdk = 28
)
# Bukan "Stop": cargo menulis progres ke stderr; kegagalan dicek lewat $LASTEXITCODE.
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$core = Join-Path $root "core"
$app = Join-Path $root "apps\android\app"
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
$cargo = Join-Path $cargoHome "bin\cargo.exe"
if (-not (Test-Path $cargo)) { $cargo = "cargo" }

# Lokasi SDK/NDK: ANDROID_HOME → D:\Android\Sdk → %LOCALAPPDATA%\Android\Sdk
$sdk = @($env:ANDROID_HOME, $env:ANDROID_SDK_ROOT, "D:\Android\Sdk", "$env:LOCALAPPDATA\Android\Sdk") |
    Where-Object { $_ -and (Test-Path (Join-Path $_ "ndk")) } | Select-Object -First 1
if (-not $sdk) { throw "Android SDK dengan NDK tidak ditemukan (set ANDROID_HOME)" }
if (-not $env:ANDROID_NDK_HOME) {
    $ndk = Get-ChildItem (Join-Path $sdk "ndk") -Directory | Sort-Object { [version]($_.Name -replace '-.*$', '') } | Select-Object -Last 1
    $env:ANDROID_NDK_HOME = $ndk.FullName
}
Write-Output "NDK: $env:ANDROID_NDK_HOME"

$jni = Join-Path $app "src\main\jniLibs"
$ndkArgs = @("ndk", "--platform", "$MinSdk", "-o", $jni)
foreach ($a in $Abi) { $ndkArgs += @("-t", $a) }
$ndkArgs += @("build", "--lib")
if ($Release) { $ndkArgs += "--release" }

Push-Location $core
& $cargo @ndkArgs
$buildExit = $LASTEXITCODE
Pop-Location
if ($buildExit -ne 0) { throw "cargo ndk build gagal" }

# Binding Kotlin. Build rilis di-strip (profil release `strip = true`) sehingga metadata UniFFI hilang dari .so;
# binding dibuat dari library host debug yang tidak di-strip — API-nya identik untuk semua target.
$gen = Join-Path $app "src\main\java"
Push-Location $core
& $cargo build --quiet --lib
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $core "target" }
$hostLib = @("goshell_core.dll", "libgoshell_core.so", "libgoshell_core.dylib") |
    ForEach-Object { Join-Path $targetDir "debug\$_" } | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $hostLib) { $hostLib = Join-Path $jni ($Abi[0] + "\libgoshell_core.so") }
& $cargo run --quiet --features bindgen --bin uniffi-bindgen -- generate --library $hostLib --language kotlin --out-dir $gen --no-format
$bindgenExit = $LASTEXITCODE
Pop-Location
if ($bindgenExit -ne 0) { throw "uniffi-bindgen (kotlin) gagal" }

Write-Output "OK: libgoshell_core.so ($($Abi -join ', ')) + binding Kotlin (uniffi.goshell_core) siap"
