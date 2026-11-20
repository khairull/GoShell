# Tes end-to-end GoShell terhadap server di Docker (Windows).
#   powershell -ExecutionPolicy Bypass -File scripts\test-docker.ps1 [-Keep]
# Menjalankan: goshell-ssh (127.0.0.1:2222), goshell-jump (127.0.0.1:2223), goshell-pg (127.0.0.1:55432, TLS).
# -Keep: biarkan container hidup setelah tes (untuk uji manual di app). Hapus: scripts\test-docker.ps1 -Down
param([switch]$Keep, [switch]$Down)
$ErrorActionPreference = "Continue"
$root = Split-Path -Parent $PSScriptRoot
$names = "goshell-ssh", "goshell-jump", "goshell-pg"

function Remove-Lab {
    foreach ($n in $names) { docker rm -f $n 2>$null | Out-Null }
    docker network rm goshell-net 2>$null | Out-Null
}
if ($Down) { Remove-Lab; "lab Docker dihapus"; return }

$dir = Join-Path $env:TEMP "goshell-docker-test"
if (Test-Path $dir) { Remove-Item -LiteralPath $dir -Recurse -Force }
New-Item -ItemType Directory -Force "$dir\certs" | Out-Null

# Key klien uji
& "$env:SystemRoot\System32\OpenSSH\ssh-keygen.exe" -q -t ed25519 -N '""' -C "goshell-uji" -f "$dir\client" | Out-Null
if (-not (Test-Path "$dir\client")) { throw "ssh-keygen gagal" }

# Sertifikat CA + server PostgreSQL
docker run --rm -v "${dir}\certs:/out" -v "$PSScriptRoot\docker-test:/s:ro" alpine:3.20 sh /s/make-certs.sh
if (-not (Test-Path "$dir\certs\server.crt")) { throw "pembuatan sertifikat gagal" }

Remove-Lab
docker network create goshell-net | Out-Null
docker build -q -t goshell-ssh-uji -f "$PSScriptRoot\docker-test\Dockerfile.ssh" "$PSScriptRoot\docker-test" | Out-Null
if ($LASTEXITCODE -ne 0) { throw "docker build gagal" }

docker run -d --name goshell-ssh --network goshell-net -p 127.0.0.1:2222:22 goshell-ssh-uji | Out-Null
docker run -d --name goshell-jump --network goshell-net -p 127.0.0.1:2223:22 goshell-ssh-uji | Out-Null
docker run -d --name goshell-pg --network goshell-net -p 127.0.0.1:55432:5432 -e POSTGRES_PASSWORD=UjiPg123 `
    -v "${dir}\certs:/certs-src:ro" --entrypoint sh postgres:16-alpine -c `
    "mkdir -p /certs && cp /certs-src/server.crt /certs-src/server.key /certs/ && chown postgres /certs/* && chmod 600 /certs/server.key && exec docker-entrypoint.sh postgres -c ssl=on -c ssl_cert_file=/certs/server.crt -c ssl_key_file=/certs/server.key" | Out-Null

# authorized_keys + folder jebakan (nama file berbahaya yang sah di Linux)
$pub = (Get-Content "$dir\client.pub" -Raw).Trim()
foreach ($n in "goshell-ssh", "goshell-jump") {
    docker exec $n sh -c "echo '$pub' > /home/uji/.ssh/authorized_keys && chown uji:uji /home/uji/.ssh/authorized_keys && chmod 600 /home/uji/.ssh/authorized_keys"
}
docker exec goshell-ssh sh -c 'mkdir -p /home/uji/jebakan && echo aman > /home/uji/jebakan/biasa.txt && echo pwned > "/home/uji/jebakan/..\..\pwned.txt" && echo pwned > "/home/uji/jebakan/C:pwned2.txt" && chown -R uji:uji /home/uji/jebakan'

# Tunggu PostgreSQL siap
for ($i = 0; $i -lt 30; $i++) { docker exec goshell-pg pg_isready -q 2>$null; if ($LASTEXITCODE -eq 0) { break }; Start-Sleep 1 }
Start-Sleep 2

"lab siap di $dir"
Push-Location (Join-Path $root "core")
$env:GOSHELL_DOCKER_DIR = $dir
cargo test --test ssh_docker -- --nocapture
$code = $LASTEXITCODE
Remove-Item Env:GOSHELL_DOCKER_DIR
Pop-Location

if (-not $Keep) { Remove-Lab; Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue }
else { "container dibiarkan hidup (hapus: scripts\test-docker.ps1 -Down); key klien: $dir\client" }
exit $code
