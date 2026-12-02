# Catatan Rilis — GoShell untuk Linux

Seluruh perubahan penting untuk **GoShell Linux** (`id.my.elkhair.goshell`) dicatat di berkas ini.

---

## [0.8.2-linux] — 2026-12-02

Rilis perdana **GoShell untuk Linux (Debian & Ubuntu `amd64`)** dengan paritas fitur penuh terhadap **GoShell Windows `v0.8.2`** dan kompatibilitas penuh `VAULT_SCHEMA = 3` (Windows ↔ Linux ↔ Android).

### Tahap 1 — Fondasi Linux Native & Kamus CLI
- **Core & Vault (`goshell-core`):** Argon2id + XChaCha20-Poly1305 (`VAULT_SCHEMA = 3`), rotasi cadangan `.bak1`–`.bak5`, izin POSIX `0600`/`0700`, audit log berantai hash.
- **SSH & Terminal Linux:** Engine `russh` murni, shell lokal POSIX PTY (`bash`/`zsh`/`sh`/`$SHELL`), Serial Linux (`/dev/ttyUSB*`, `/dev/ttyACM*`, `/dev/ttyS*`), Telnet, X11 auto-detect `xauth`, SudoGuard tahan UTF-8, clipboard native Linux (`wl-copy`/`wl-paste`/`xclip`/`xsel`) untuk *copy-on-select* & klik-kanan paste.
- **SFTP & Transfer:** Browser dua panel, antrean transfer *resumable* terenkripsi, `chmod`, serta Editor Teks SFTP bawaan (`<= 1 MiB`).
- **Database Workspace Multi-Tab:** 8 engine (`PostgreSQL`, `MySQL`, `MariaDB`, `SQL Server`, `SQLite`, `Redis`, `MongoDB`, `ClickHouse`) murni `rustls` tanpa `libssl` sistem, pohon `DATABASE` & `SISTEM` ala phpMyAdmin/GoShell Windows, tunnel SSH.
- **Cloud Sync & OAuth:** GoCloud / Nextcloud Login Flow v2 dan Google Drive OAuth Desktop PKCE bawaan dengan halaman callback bertema gelap GoShell.
- **Panel Samping Terminal & Kamus CLI:** 3 tab cepat (**Snippets** `Ctrl+Shift+S`, **Riwayat Sesi** `Ctrl+Shift+H`, **Kamus CLI 90+ entri** `Ctrl+Shift+K`).

### Tahap 2 — Produktivitas, API Client, Keamanan UX & Kolaborasi Team
- **Impor `~/.ssh/config`:** parser konfigurasi SSH standar maupun berkas kustom.
- **Snippets Dinamis:** dukungan parameter `{{nama}}` dan `{{nama=bawaan}}` dengan modal isian sebelum eksekusi.
- **5 Tema Terminal & Zoom Font:** `dark`, `light`, `neon`, `high-contrast`, `hacker` + `Ctrl +` / `Ctrl -` / `Ctrl 0`.
- **Keamanan UX:** **Auto-Lock Idle** (`0/5/15/30/60` menit) dan **Lihat & Salin Password** (Host SSH & Database) dengan verifikasi Master Password + auto-hide 60 detik.
- **API Client Tersinkron Vault v3:** Collections, Environments (`{{var}}` + variabel dinamis), History, Headers/Auth/Body (JSON/GraphQL/Text), dan Impor Postman v2.1 JSON.
- **Peningkatan Database Workspace:** Impor URI / `.env`, Run Selected SQL, Destructive SQL Guard (`DROP`/`TRUNCATE`/`DELETE` atau `UPDATE` tanpa `WHERE`), sort header kolom, filter hasil, ekspor Markdown & TSV.
- **Kolaborasi Team E2E Lengkap:** dukungan seluruh **5 jenis aset** (Host SSH, Database, SSH Key, Snippet, Port Forward), modal **Tambah Aset Sekaligus**, pencarian & filter aset, serta pintasan **Bagikan ke Team** langsung dari kartu Host & Database.
- **Detektor VPN Linux & Panduan Interaktif:** pantauan antarmuka VPN `/sys/class/net` dan panduan interaktif 8 bab (`?`).

### Tahap 3 — Polish & Kesiapan Rilis Produksi
- **Broadcast Command & Split-Pane:** bar perintah cepat inline pada Mode Broadcast + penerusan otomatis Snippets, Riwayat Sesi, dan Kamus CLI ke seluruh tab target Broadcast.
- **Auto-Sync Cloud & Team:** sinkronisasi terjadwal kini mencakup `team_sync_all`, ditambah sinkronisasi Team otomatis di latar belakang setiap kali aset Team diubah.
- **Ekspor Database Lanjutan:** dukungan salin **JSON**, **SQL `INSERT`**, dan klik-ganda salin isi sel.
- **Pengujian & Paket Portabel:** tambahan 6 unit test utilitas (`npm test` 11/11 lulus), skrip build AppImage (`scripts/wsl-build-appimage.sh`), dan daftar uji rilis bare-metal Debian/Ubuntu.
