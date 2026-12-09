# Uji kompatibilitas format vault GoShell lintas salinan core Rust (Windows, Android, Linux).
#
# Untuk tiap core dibuat crate probe sementara di -DirKerja (dependensi goshell-core = path core itu, Cargo.lock
# disalin dari core itu) yang menjalankan core/tests/compat/probe.rs: buka fixture, merge_remote, simpan ulang, lalu
# isi vault hasil dibaca mentah. Terakhir hasil semua core dibandingkan dengan referensi (core Windows).
#
# Repo Android & Linux hanya DIBACA: tidak ada berkas yang ditulis ke sana; build memakai CARGO_TARGET_DIR sendiri.
# Android HEAD (versi ter-commit) diambil dengan `git archive` ke -DirKerja, working tree Android diuji terpisah.
#
# Pakai:
#   scripts\uji-kompat-vault.ps1                      # semua core yang ditemukan
#   scripts\uji-kompat-vault.ps1 -Hanya windows,linux
#   scripts\uji-kompat-vault.ps1 -BuatFixture         # enkripsi ulang fixture dari tests/fixtures/vault_kompat/sumber
# Kode keluar 1 bila ada field hilang / hasil merge berbeda dari referensi.

param(
    [string[]]$Hanya = @(),
    [string]$DirKerja = (Join-Path $env:TEMP "goshell-kompat-vault"),
    [switch]$BuatFixture
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$shell = Split-Path -Parent $repo
$fixtures = Join-Path $repo "core\tests\fixtures\vault_kompat"
$probeSrc = (Join-Path $repo "core\tests\compat\probe.rs") -replace '\\', '/'
$hasil = Join-Path $DirKerja "hasil"
$target = Join-Path $DirKerja "target"
$env:AWS_LC_SYS_PREBUILT_NASM = "1"
New-Item -ItemType Directory -Force $DirKerja, $hasil | Out-Null

function Get-CoreVersion([string]$core) {
    $m = Select-String -Path (Join-Path $core "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    if ($m) { $m.Matches[0].Groups[1].Value } else { "?" }
}

function Get-GitInfo([string]$dir) {
    $b = (git -C $dir rev-parse --abbrev-ref HEAD).Trim()
    $c = (git -C $dir rev-parse --short HEAD).Trim()
    "$b@$c"
}

# ---- Daftar core
$targets = @()
$win = Join-Path $repo "core"
$targets += [pscustomobject]@{ Label = "windows"; Core = $win; Lock = (Join-Path $win "Cargo.lock");
    Ket = "Windows $(Get-CoreVersion $win) working tree ($(Get-GitInfo $repo))" }

$and = Join-Path $shell "goshell-android"
if (Test-Path (Join-Path $and "core\Cargo.toml")) {
    # Versi ter-commit: salin lewat git archive (repo Android tidak disentuh)
    $headDir = Join-Path $DirKerja "src\android-head"
    if (Test-Path $headDir) { Remove-Item -Recurse -Force $headDir }
    New-Item -ItemType Directory -Force $headDir | Out-Null
    $tar = Join-Path $DirKerja "android-head.tar"
    git -C $and archive --format=tar -o $tar HEAD core
    if ($LASTEXITCODE -ne 0) { throw "git archive Android gagal" }
    # tar.exe bawaan Windows (tar GNU dari Git Bash menganggap "C:" sebagai host jarak jauh)
    & (Join-Path $env:SystemRoot "System32\tar.exe") -xf $tar -C $headDir
    if ($LASTEXITCODE -ne 0) { throw "ekstrak Android HEAD gagal" }
    Remove-Item $tar
    $andHead = Join-Path $headDir "core"
    $targets += [pscustomobject]@{ Label = "android-head"; Core = $andHead; Lock = (Join-Path $andHead "Cargo.lock");
        Ket = "Android $(Get-CoreVersion $andHead) ter-commit ($(Get-GitInfo $and))" }
    $dirty = (git -C $and status --porcelain -- core) -join ""
    $wtKet = if ($dirty) { "working tree, ada perubahan belum di-commit" } else { "working tree = HEAD" }
    $targets += [pscustomobject]@{ Label = "android-wt"; Core = (Join-Path $and "core"); Lock = (Join-Path $and "core\Cargo.lock");
        Ket = "Android $(Get-CoreVersion (Join-Path $and 'core')) $wtKet ($(Get-GitInfo $and))" }
} else { Write-Host "Lewati Android: $and\core tidak ada" }

$lin = Join-Path $shell "goshell-linux"
$linCore = Join-Path $lin "crates\goshell-core"
if (Test-Path (Join-Path $linCore "Cargo.toml")) {
    $dirty = (git -C $lin status --porcelain -- crates/goshell-core) -join ""
    $wtKet = if ($dirty) { "working tree, ada perubahan belum di-commit" } else { "working tree = HEAD" }
    $targets += [pscustomobject]@{ Label = "linux"; Core = $linCore; Lock = (Join-Path $lin "Cargo.lock");
        Ket = "Linux $(Get-CoreVersion $linCore) $wtKet ($(Get-GitInfo $lin))" }
} else { Write-Host "Lewati Linux: $linCore tidak ada" }

if ($Hanya.Count -gt 0) {
    $targets = @($targets | Where-Object { $Hanya -contains $_.Label -or $_.Label -eq "windows" })
}

# ---- Build & jalankan probe per core
function Build-Probe($t) {
    $dir = Join-Path $DirKerja "probe-$($t.Label)"
    New-Item -ItemType Directory -Force $dir | Out-Null
    $corePath = $t.Core -replace '\\', '/'
    $toml = @"
[package]
name = "kompat-vault-$($t.Label)"
version = "0.0.0"
edition = "2024"
publish = false

[[bin]]
name = "probe-$($t.Label)"
path = "$probeSrc"

[features]
db_meta = []

[dependencies]
goshell-core = { path = "$corePath" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
argon2 = "0.6"
chacha20poly1305 = "0.11"
getrandom = "0.3"

[profile.dev]
debug = 0

[profile.dev.package.argon2]
opt-level = 3

[profile.dev.package.blake2]
opt-level = 3

[workspace]
"@
    [IO.File]::WriteAllText((Join-Path $dir "Cargo.toml"), $toml)
    # Kunci versi dependensi sama dengan core yang diuji (hanya disalin bila belum ada, agar build ulang cepat)
    if (-not (Test-Path (Join-Path $dir "Cargo.lock")) -and (Test-Path $t.Lock)) { Copy-Item $t.Lock (Join-Path $dir "Cargo.lock") }
    $feat = @()
    if (Select-String -Path (Join-Path $t.Core "src\vault.rs") -Pattern 'pub fn db_meta\(' -Quiet) { $feat = @("--features", "db_meta") }
    Write-Host "== build probe $($t.Label) ($($t.Ket))"
    cargo build --quiet --manifest-path (Join-Path $dir "Cargo.toml") --target-dir $target @feat
    if ($LASTEXITCODE -ne 0) { throw "build probe $($t.Label) gagal" }
    Join-Path $target "debug\probe-$($t.Label).exe"
}

$exe = @{}
foreach ($t in $targets) { $exe[$t.Label] = Build-Probe $t }

if ($BuatFixture) {
    & $exe["windows"] buat-fixture $fixtures
    if ($LASTEXITCODE -ne 0) { throw "buat-fixture gagal" }
}

Get-ChildItem $hasil -Directory -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force
foreach ($t in $targets) {
    & $exe[$t.Label] jalankan $fixtures $hasil $t.Label $t.Ket
    if ($LASTEXITCODE -ne 0) { throw "probe $($t.Label) gagal" }
}

& $exe["windows"] banding $fixtures $hasil windows
$code = $LASTEXITCODE
Write-Host ""
Write-Host "Ringkasan: $(Join-Path $hasil 'ringkasan.md')"
exit $code
