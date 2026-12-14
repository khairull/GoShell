# Arsitektur Teknis GoShell untuk Linux

Dokumen ini menjelaskan struktur kode, pemisahan tanggung jawab, desain keamanan, dan alur build **GoShell Linux (`v0.8.3`)**.

> **Evaluasi tiga platform (2026-12-10):** saran prioritas & rancangan lintas platform beserta tindakan khusus Linux ada di [SARAN-PRIORITAS-RANCANGAN.md](SARAN-PRIORITAS-RANCANGAN.md).

---

## 1. Struktur Repositori

```text
goshell-linux/
├── crates/goshell-core/    # Pustaka inti Rust (lintas platform, 65+ unit test)
│   └── src/
│       ├── crypto.rs       # Argon2id + XChaCha20-Poly1305, zeroize
│       ├── vault.rs        # Penyimpanan VAULT_SCHEMA = 4 (fase A: baca 4, tulis ≤ 3) & rotasi .bak1–.bak5
│       ├── model.rs        # Host, SshKey, Snippet, DbConnection, PortForward, ApiStore
│       ├── ssh.rs          # Klien SSH murni (russh) + Jump Host + Proxy
│       ├── sftp*.rs        # SFTP client, tree, resumable transfer
│       ├── db.rs           # 8 engine database (TLS via rustls, zero libssl sistem)
│       ├── sync.rs         # Sinkronisasi GoCloud / Nextcloud (Login Flow v2 + WebDAV)
│       ├── drive.rs        # Sinkronisasi Google Drive (appDataFolder)
│       ├── team.rs         # Kolaborasi Team E2E (Ed25519 + X25519 + XChaCha20-Poly1305)
│       ├── audit.rs        # Audit log berantai hash
│       └── ai/             # Agen AI: kebijakan perintah, pembungkus OSC 133, penyaring rahasia
├── crates/goshell-bridge/  # Jembatan MCP stdio ⇄ socket GoShell (main.rs sama dengan bridge/ di branch windows)
├── src-tauri/              # Backend desktop Tauri 2 khusus Linux (21 unit test)
│   ├── permissions/        # Daftar perintah IPC yang diizinkan (desktop-api.toml)
│   └── src/
│       ├── main.rs         # Bootstrap Tauri, deteksi WSLg, registrasi IPC
│       ├── api.rs          # Vault, Host, Key, Snippet, SSH config import, VPN, Clipboard
│       ├── api_client.rs   # HTTP API Client (reqwest rustls) & impor Postman v2.1
│       ├── databases.rs    # Multi-tab DB workspace, browse, struktur, query, CSV export
│       ├── sessions.rs     # Manajemen sesi terminal & integrasi SudoGuard
│       ├── sudo_guard.rs   # Deteksi prompt sudo sah, anti-spoofing, aman UTF-8
│       ├── local.rs        # Pseudo-terminal POSIX (openpty + TIOCSWINSZ)
│       ├── serial.rs       # Konsol serial Linux (/dev/ttyUSB*, ACM*, S*)
│       ├── google.rs       # OAuth Desktop PKCE + callback HTML bertema GoShell
│       ├── cloud.rs        # Pembungkus sinkronisasi Nextcloud & kredensial terikat tujuan
│       ├── team.rs         # Endpoint IPC Team E2E (5 jenis aset)
│       ├── cli_dict.rs     # Kamus CLI 90+ entri & parser urutan tombol mentah
│       ├── agent/          # Agen AI: bridge Unix socket (SO_PEERCRED + rantai /proc), hub, penanda OSC 133
│       ├── screenshots/    # Skrinsut .gsshot: potret webview (snap.rs), galeri, laporan (report.rs)
│       └── ...             # forwarding, monitor, recordings, transfers, hello, updater
├── src/                    # Frontend Svelte 5 + TypeScript + @xterm/xterm 6
│   ├── App.svelte          # Shell aplikasi, Split/Broadcast, Auto-Sync, Auto-Lock Idle
│   ├── lib/                # types.ts, snippets.ts, dbExport.ts, highlight.ts, security.ts, agent.ts
│   └── components/         # HostsPage, HostEditor, TerminalPane, TerminalSidePanel,
│                           # DatabaseWorkspace, ApiClientPage, TeamPage, SftpPage, dll.
│                           # AgentPage + AgentApproval (Agen AI)
├── scripts/                # Skrip uji & build WSL2/Linux (.deb & .AppImage)
└── tests/                  # Pengujian unit Node (--experimental-strip-types)
```

---

## 2. Prinsip Keamanan Utama

1. **Kredensial Tidak Pernah Bocor ke View Daftar:**
   - `HostView` (`src-tauri/src/state.rs`) dan `db_connections` (`src-tauri/src/databases.rs`) selalu menghapus field `password` dan hanya mengirim boolean `hasPassword` / `has_password`.
   - Melihat kata sandi melalui `vault_reveal_host_password` atau `vault_reveal_db_password` mewajibkan verifikasi ulang **Master Password Vault** di sisi Rust dan otomatis disembunyikan setelah 60 detik di UI.
2. **Isolasi Rahasia OAuth saat Build:**
   - Kredensial OAuth Desktop Google (`GOSHELL_GOOGLE_CLIENT_ID` & `GOSHELL_GOOGLE_CLIENT_SECRET`) dibaca hanya saat kompilasi (`option_env!`) dari berkas `.env` di luar repositori dan tidak pernah disimpan atau di-commit ke Git.
3. **Izin Berkas Ketat POSIX:**
   - Direktori data (`~/.local/share/id.my.elkhair.goshell/`) disetel `0700`, berkas vault dan konfigurasi terenkripsi disetel `0600`.
4. **SudoGuard & Perlindungan Clipboard/Paste:**
   - SudoGuard memverifikasi prompt sudo secara aman terhadap batas karakter UTF-8 (`catch_unwind` + mutex recovery) agar terminal tidak pernah macet.
   - Penempelan teks multi-baris atau berisi karakter kontrol memicu dialog pratinjau sebelum dikirim ke terminal.
5. **Bridge Agen AI hanya untuk agen yang diluncurkan GoShell (Tahap 5, belum aktif di UI):**
   - Socket `$XDG_RUNTIME_DIR/goshell/bridge-<pid>-<acak>.sock` (folder `0700` milik pengguna, bukan symlink; socket
     `0600`; tanpa `XDG_RUNTIME_DIR`: `/tmp/goshell-<uid>/`).
   - `hello` wajib: token per peluncuran, UID klien dari `SO_PEERCRED` sama dengan pengguna aplikasi, PID klien turunan
     proses tab agen (rantai induk `/proc/<pid>/stat` dengan cek waktu mulai agar PID daur ulang tidak lolos), satu token
     satu koneksi hidup. Mencabut agen langsung menutup koneksinya, termasuk saat alat sedang berjalan.
   - Kebijakan perintah & penyaring rahasia dari core (`goshell_core::ai`); konfigurasi agen lokal, tidak masuk vault/Team.
   - Setiap perintah agen lewat kartu persetujuan (kedaluwarsa 5 menit = ditolak) dan diketik di tab server yang
     terlihat. Penanda selesai OSC 133 bernonce dibaca di backend (`agent/stream.rs`; di Windows oleh `term.js`).
     Mengunci vault atau menutup aplikasi mencabut semua agen.
   - Tab agen (`agent:<id>`) menjalankan CLI agen resmi di PTY lokal (`agent/launcher.rs`). Konfigurasi global pengguna
     tidak diubah, kecuali entri `goshell` di `~/.gemini/config/mcp_config.json` untuk Antigravity (dicabut saat agen
     berhenti; entri lain dibiarkan). `goshell-bridge` dipasang di `/usr/bin` oleh paket .deb/.AppImage.
   - UI: halaman Agen AI (`AgentPage.svelte`), kartu persetujuan (`AgentApproval.svelte`, tidak bisa ditutup dengan Esc;
     perintah boleh diedit dan dinilai ulang backend). Tab server yang dibuka agen memakai ID sesi dari hub, diletakkan di
     kiri tab agen dalam split, dan tidak merebut fokus keyboard.

6. **Skrinsut terenkripsi (`src-tauri/src/screenshots/`):**
   - Gambar diambil dari webview sendiri: `webkit_web_view_get_snapshot` (area terlihat) di thread GTK, lalu dipotong ke
     `SnapRect` (piksel CSS × skala gambar/lebar webview). Tidak memakai portal tangkap layar, jadi tidak ada izin sistem dan
     aplikasi lain tidak ikut terpotret. macOS memakai antarmuka yang sama (`snap::snapshot_webview`) lewat `crate::macsnap`.
   - Berkas `.gsshot` ditulis core (`Vault::shot_write`, format sama dengan Windows/Android). Waktu `waktu` dan cap nama
     berkas berasal dari jam lokal UI (tanpa pustaka zona waktu di Rust) dan divalidasi backend.
   - Teks layar terminal disaring `redact_secrets` saat disimpan dan sekali lagi saat diberikan ke agen. PNG tanpa enkripsi
     hanya keluar lewat ekspor (dialog + peringatan), folder laporan, atau folder agen yang dihapus saat agen berhenti.
   - `skrinsut_terminal` (agen): backend mengirim event `shot-agent-request`; UI menampilkan tab itu, menjawab
     `shot_agent_reply` dengan area pane + teks layar, lalu backend memotret (batas 15 detik).

---

## 3. Adaptasi Lingkungan Desktop Linux & WSLg

- **Wayland / X11 / WSLg:** Di WSLg, `WEBKIT_DISABLE_DMABUF_RENDERER=1` dan `NO_AT_BRIDGE=1` diterapkan otomatis di `main.rs` sambil tetap memakai Wayland bawaan agar jendela tampil normal.
- **Clipboard Native:** `clipboard_write` dan `clipboard_read` di `src-tauri/src/api.rs` mendeteksi otomatis utilitas sistem (`wl-copy`/`wl-paste` di Wayland, `xclip`/`xsel` di X11, serta fallback `clip.exe` di WSL2) dengan `Stdio::null()` agar proses latar clipboard tidak menahan eksekusi.
- **Pembuka Browser Eksternal:** `open_external` memakai `xdg-open` di Linux desktop standar dan otomatis memakai `rundll32.exe url.dll,FileProtocolHandler` (atau `wslview`) saat berjalan di WSL2 agar alur login OAuth Nextcloud/Google Drive selalu lancar.

---

## 4. Pipeline Build & Distribusi

- **Target ABI:** Dibangun pada **Ubuntu 22.04 LTS (`glibc 2.35`)** agar biner berjalan mulus di Ubuntu 22.04/24.04/26.04 dan Debian 12/13.
- **Dependensi Runtime `.deb`:** `Depends: libwebkit2gtk-4.1-0, libgtk-3-0`, `Recommends: xdg-utils, libsecret-tools, xauth, wl-clipboard, xclip`.
- **Format Paket:** `.deb` (`scripts/wsl-build-deb.sh`) dan `.AppImage` (`scripts/wsl-build-appimage.sh`) dengan checksum `SHA256SUMS-linux.txt`.
- **Tanda tangan rilis:** `node scripts/rilis-linux.mjs --key <kunci-rilis> --base-url https://.../` membuat `SHA256SUMS-linux.txt.sig`
  dan `latest-linux.json` (envelope `{"manifest","signature"}` untuk updater), dengan kunci Ed25519 dan namespace `goshell-release`
  yang sama dengan `verify_release_signature` di core. Updater (`src-tauri/src/updater.rs`) hanya menawarkan paket dari manifest yang
  tanda tangannya valid untuk kunci publik yang dikonfigurasi pengguna, lalu mencocokkan ukuran dan SHA-256 paket sebelum dipasang.
- **Pembaruan otomatis (sejak 2026-12-11):**
  - Kunci publik rilis Linux ada di `src-tauri/release-public-key.pub` (`SHA256:NXsViA0xSYIPoW1qHDo7MdnEK4pPFuWxCdxCJvPBHk0`) dan
    ikut di-build. Kunci privatnya di luar repo: `D:\claude\shell\goshell-linux-release-key`.
  - Alamat manifest bawaan diisi saat build lewat `GOSHELL_UPDATE_URL` (HTTPS, menunjuk ke `latest-linux.json`), atau dari berkas
    di luar repo `../goshell-linux-release.env` berisi `GOSHELL_UPDATE_URL=https://.../latest-linux.json`. Tanpa alamat itu,
    build berperilaku seperti sebelumnya (pengguna mengisi sumber sendiri).
  - Selama pengguna belum mengatur sumber sendiri (`manual`), sumber bawaan dipakai dan diperiksa otomatis tiap 6 jam, sama seperti
    versi Windows (Store). Tombol "Pakai sumber bawaan GoShell" mengembalikannya.
  - Pemasangan: bila aplikasi berjalan dari `/usr/bin/goshell` (paket .deb) dan `pkexec` tersedia, paket yang sudah diverifikasi
    dipasang lewat `pkexec apt-get install` (sistem meminta password administrator), lalu aplikasi menawarkan mulai ulang.
    Selain itu (AppImage, build pengembang, atau sistem tanpa polkit seperti WSL) folder paket dibuka dan panel menampilkan
    perintah `sudo apt install` untuk paket terverifikasi.
  - Alur rilis: (1) `scripts/wsl-build-deb.sh`; (2) `node scripts/rilis-linux.mjs --key ../goshell-linux-release-key --base-url
    https://.../`; (3) unggah `GoShell_<versi>_amd64.deb`, `SHA256SUMS-linux.txt(.sig)`, `latest-linux.json`, `index.html` dan
    `.htaccess` ke alamat itu, lalu pindahkan paket versi lama ke tempat sampah.
  - `index.html` adalah halaman unduhan folder rilis (templat `scripts/landing-linux.html`, diisi oleh `rilis-linux.mjs`), dan
    `.htaccess` (`Options -Indexes`) mematikan daftar isi folder Apache. Untuk menulis ulang halaman saja tanpa passphrase:
    `node scripts/rilis-linux.mjs --landing-only --public-key ../goshell-linux-release-key.pub --deb dist-deb/GoShell_<versi>_amd64.deb`.
    Versi di `tauri.conf.json` harus lebih tinggi dari versi terpasang agar ditawarkan.
- **CI:** `.gitlab-ci.yml` (branch `linux`) hanya menguji (`core:test`, `linux:frontend`, `linux:tauri`); paket dan tanda tangan
  dibuat lokal karena butuh rahasia.

---

## 5. Format Data API Client Lintas Platform

Koleksi, environment, dan riwayat API Client disimpan sebagai **satu string JSON** di field vault `api_store_json`
(`ApiStore` di `crates/goshell-core`). Field ini ikut Cloud Sync dan diselesaikan **last-writer-wins utuh** (yang terbaru menimpa
seluruh isi), sehingga GoShell Windows, Linux, dan Android **wajib memakai format yang sama**.

**Format kanonik** = format GoShell Windows (`apps/windows/GoShell/Core/ApiStoreModel.cs`), nama properti PascalCase:

```json
{
  "Requests": [{
    "Id": "…", "Name": "Login", "Collection": "Auth", "Method": "POST", "Url": "{{base_url}}/login",
    "Params":  [{ "Key": "v", "Value": "2", "Enabled": true, "IsSecret": false, "Description": "" }],
    "Headers": [{ "Key": "Accept", "Value": "application/json", "Enabled": true }],
    "AuthKind": "none|bearer|basic|apikey|oauth2", "AuthToken": "", "AuthUser": "", "AuthPass": "",
    "ApiKeyName": "X-API-Key", "ApiKeyIn": "header|query",
    "BodyKind": "none|json|raw|form|multipart|graphql", "BodyText": "", "GraphqlVars": "",
    "…": "field khusus Windows (FormFields, MultipartFields, Assertions, Extractors, OAuth*, TimeoutSecs, ProxyUrl, …)"
  }],
  "Environments": [{ "Id": "…", "Name": "Lokal", "Variables": [{ "Key": "base_url", "Value": "…", "Enabled": true, "IsSecret": false }] }],
  "ActiveEnvId": "… atau null",
  "History": [{ "Id": "…", "TimestampMs": 0, "Method": "GET", "Url": "…", "StatusCode": 200, "ElapsedMs": 12, "Snapshot": { "…": "request" } }]
}
```

**Penjaga format = core Rust.** `crates/goshell-core/src/api_store.rs` (`normalize`) dipanggil `Vault::api_store()` dan
`Vault::set_api_store()`: setiap baca & simpan, isi dinormalkan ke format kanonik, divalidasi (JSON rusak → `CoreError::Invalid`),
format lama dimigrasi, riwayat dipangkas ke 50, dan properti tak dikenal dipertahankan. Aplikasi (Linux, Windows, Android) karena itu
selalu menerima format kanonik. Berkas ini **identik** dengan `goshell/core/src/api_store.rs` milik core Windows/Android — selama kedua
core belum disatukan, ubah keduanya bersamaan dan cek dengan `cmp`.

Aturan:
- **Koleksi** tidak punya objek sendiri: request dikelompokkan berdasarkan nilai `Collection`.
- Body *Raw Text* di UI Linux (`text`) disimpan sebagai `BodyKind: "raw"`.
- **Jangan buang properti yang tidak dikenal.** Linux menyimpan sisa properti di `_raw` (`src/lib/apiStore.ts`) dan menuliskannya kembali;
  Windows memakai `[JsonExtensionData] Extra`. Ini menjaga data saat salah satu platform lebih baru/lebih lengkap.
- Tambahan field baru harus opsional (punya nilai bawaan) agar platform lain tetap bisa membaca.
- Format lama Linux ≤ 0.8.2 (`collections[].requests[]`, `environments[].vars`, `history[].at`) **hanya dimigrasi oleh core** dan tidak
  boleh ditulis lagi.
- Android hanya membaca (`ApiClientScreen.kt`, pembaca PascalCase dengan cadangan camelCase) dan tidak menulis field ini.

Uji: `api_store::tests` + `vault::tests::api_store_selalu_format_kanonik` (core Rust, kedua repo), `tests/api-store.test.mjs` (pemetaan UI
Linux), dan `apps/windows/GoShell.Tests/ApiStoreTests.cs` (model C# Windows).
