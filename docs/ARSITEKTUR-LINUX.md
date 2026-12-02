# Arsitektur Teknis GoShell untuk Linux

Dokumen ini menjelaskan struktur kode, pemisahan tanggung jawab, desain keamanan, dan alur build **GoShell Linux (`v0.8.2`)**.

---

## 1. Struktur Repositori

```text
goshell-linux/
├── crates/goshell-core/    # Pustaka inti Rust (lintas platform, 65+ unit test)
│   └── src/
│       ├── crypto.rs       # Argon2id + XChaCha20-Poly1305, zeroize
│       ├── vault.rs        # Penyimpanan VAULT_SCHEMA = 3 & rotasi .bak1–.bak5
│       ├── model.rs        # Host, SshKey, Snippet, DbConnection, PortForward, ApiStore
│       ├── ssh.rs          # Klien SSH murni (russh) + Jump Host + Proxy
│       ├── sftp*.rs        # SFTP client, tree, resumable transfer
│       ├── db.rs           # 8 engine database (TLS via rustls, zero libssl sistem)
│       ├── sync.rs         # Sinkronisasi GoCloud / Nextcloud (Login Flow v2 + WebDAV)
│       ├── drive.rs        # Sinkronisasi Google Drive (appDataFolder)
│       ├── team.rs         # Kolaborasi Team E2E (Ed25519 + X25519 + XChaCha20-Poly1305)
│       └── audit.rs        # Audit log berantai hash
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
│       └── ...             # forwarding, monitor, recordings, transfers, hello, updater
├── src/                    # Frontend Svelte 5 + TypeScript + @xterm/xterm 6
│   ├── App.svelte          # Shell aplikasi, Split/Broadcast, Auto-Sync, Auto-Lock Idle
│   ├── lib/                # types.ts, snippets.ts, dbExport.ts, highlight.ts, security.ts
│   └── components/         # HostsPage, HostEditor, TerminalPane, TerminalSidePanel,
│                           # DatabaseWorkspace, ApiClientPage, TeamPage, SftpPage, dll.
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
