# Konteks proyek GoShell (untuk asisten/agen AI)

GoShell = klien SSH/SFTP/database dengan vault terenkripsi. Branch `windows` = aplikasi Windows; core Rust dipakai
bersama aplikasi Android (worktree `../goshell-android`, dikerjakan agen lain — **jangan diubah** kecuali dokumen yang
diminta). Bahasa UI, dokumen, dan pesan commit: **Bahasa Indonesia**. Status terkini: [docs/STATUS.md](docs/STATUS.md).

## Struktur
- `core/` — Rust (vault, SSH/SFTP, DB, team, audit), diekspor ke C# lewat UniFFI. Binding C# dibuat ulang oleh
  `scripts/build-core-windows.ps1` ke `apps/windows/GoShell/Core/Generated` (jangan diedit manual).
- `apps/windows/GoShell/` — WinUI 3 (.NET 10). `Core/` model & logika, `Views/` halaman, `Terminal/` sesi ConPTY,
  `Assets/terminal/` xterm.js + `term.js`, `highlight.js` (Sorot Otomatis), font bawaan.
- `apps/windows/GoShell.Tests/` — tes logika murni (C# console, berkas di-link) + `highlight.test.js` (Node).
- `apps/windows/installer/` — Inno Setup 6.7+ (`GoShell.iss`, gambar dari `make_images.py`).

## Perintah
```powershell
$env:AWS_LC_SYS_PREBUILT_NASM = "1"; $env:DOTNET_ROOT = "$env:LOCALAPPDATA\Microsoft\dotnet"
cd core; cargo test --lib                                   # tes core
cargo test --test team_nextcloud                            # e2e Team (mock Nextcloud Python)
dotnet run --project apps/windows/GoShell.Tests             # tes C#
node apps/windows/GoShell.Tests/highlight.test.js           # tes Sorot Otomatis
scripts\build-core-windows.ps1                              # DLL core + binding (setelah ubah core)
scripts\build-windows-installer.ps1 -Version x.y.z -Arch x64
scripts\build-windows-store.ps1 -Version x.y.z              # bundle MSIX Store (x64+ARM64)
```
Build installer/Store butuh variabel `GOSHELL_GOOGLE_CLIENT_ID/SECRET` dari `../goshell-google-oauth.env` (di luar repo;
jangan dicetak atau di-commit).

## Konvensi
- Naik versi di `apps/windows/GoShell/GoShell.csproj`, `core/Cargo.toml` (+ `core/Cargo.lock`). Versi Store `x.y.z.0`
  ditulis script ke `Package.appxmanifest` — commit juga.
- Jangan commit rahasia (env OAuth, `client_secret_*.json`, kunci rilis). Stage file satu per satu, bukan `git add -A`.
- Perubahan core yang dipakai Android: utamakan tambahan (field `#[serde(default)]`, fungsi baru), hindari mengubah
  signature UniFFI yang sudah ada tanpa mencatatnya.
- Diskusikan dulu sebelum mengeksekusi perubahan kecuali diminta jelas.

## Uji di aplikasi (build Debug)
`GOSHELL_DEMO=1` + `GOSHELL_DATA_DIR=<folder baru>` (vault demo, kredensial terpisah dari aplikasi asli), lalu opsional:
`GOSHELL_DEMO_SECTION=<Section>`, `GOSHELL_DEMO_DB=1` + `GOSHELL_DEMO_DBTAB=diagram|sql|structure`, `GOSHELL_DEMO_DBMETA=1`,
`GOSHELL_DEMO_API=<url>`, `GOSHELL_DEMO_LOCAL=powershell` + `GOSHELL_DEMO_RUN=<perintah>`, `GOSHELL_DEMO_EDIT=test` +
`GOSHELL_TEST_HOST=user@host:port` + `GOSHELL_TEST_PW=…`, `GOSHELL_DEMO_SFTP=1` (+ `GOSHELL_TEST_HOST2`,
`GOSHELL_DEMO_SFTP_LEFT=1`, `GOSHELL_DEMO_RELAY=<nama>` untuk SFTP antar server), `GOSHELL_DEMO_COPIES=1`,
`GOSHELL_DEMO_TEAM=1` (team tiruan tanpa Nextcloud) + `GOSHELL_DEMO_TEAMSEL=<indeks>` + `GOSHELL_DEMO_TEAMTAB=summary|assets|members|proposals|settings`.
`GOSHELL_KNOWN_HOSTS=<berkas>` memakai known_hosts terpisah untuk uji. Pengaturan lokal ada di `<DATA_DIR>\local\settings.json`.

## Jebakan WinUI yang pernah terjadi
- Elemen tidak boleh dipasang ke induk baru selama masih punya induk lama → buat ulang wadah tiap render.
- Hanya satu `ContentDialog` boleh terbuka → di dalam dialog pakai `Flyout`.
- Exception di `async void`/fire-and-forget tertelan → tangkap dan catat ke `error.log`.

## Rilis
- Installer: `dist\GoShell-x.y.z-Windows-<arch>-Setup.exe`; tag git `vx.y.z`.
- Microsoft Store: produk **GoShell SSH Client** (`9NLMVVDMN0VZ`), langkah & teks di [docs/STORE-LISTING.md](docs/STORE-LISTING.md).
  Partner Center dikerjakan di panel browser bawaan aplikasi (pengguna login sendiri); bundle besar diunggah pengguna;
  konfirmasi sebelum *Submit for certification*. Rilis Store berikutnya: sertakan pembaruan in-app via `StoreContext`.

## Eksperimen Agen AI (branch `eksperimen/agen-ai` saja)
Worktree ini berisi eksperimen fitur Agen AI ([docs/RENCANA-AGEN-AI.md](docs/RENCANA-AGEN-AI.md) §0). Aturan: jangan
ubah `core/` atau format vault; kode baru hanya di `apps/windows/GoShell/Agent/` dan `experimental/goshell-bridge/`;
sambungan ke kode lama ditandai `EKSPERIMEN-AGEN-AI` dan aktif hanya bila `GOSHELL_EXPERIMENT_AI=1` atau pengaturan
eksperimen dinyalakan; tanpa naik versi/rilis. `Core/Generated` & `Native/` disalin dari worktree `windows` (tidak perlu
build core).
Uji: `dotnet run --project apps/windows/GoShell.Tests` (termasuk `AgentPolicyTests`); `cargo build --release` di
`experimental/goshell-bridge`; app Debug dengan `GOSHELL_EXPERIMENT_AI=1`, `GOSHELL_DEMO_AGENT=1|codex|antigravity` (buka tab agen),
`GOSHELL_DEMO_AGENT_APPROVE=1|0` (persetujuan otomatis, Debug + demo saja), server semu `wsl-lokal` (Debug + demo saja).
Tab Antigravity menyunting entri `goshell` di `~/.gemini/config/mcp_config.json` milik pengguna (dicabut saat tab ditutup) —
jangan ubah entri lain di berkas itu. Konfigurasi agen AI hanya milik akun pengguna: jangan masukkan ke `TeamBundle`; host/aset
Team tetap boleh dipakai agen.
