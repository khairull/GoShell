# GoShell untuk Android

**Klien SSH native untuk Android (ponsel & tablet) dengan fokus keamanan** — terminal SSH, SFTP + editor teks auto-upload, klien database, port forwarding, API Client, Manajemen Team, dan alat jaringan dalam satu aplikasi. Satu vault terenkripsi yang kompatibel penuh dengan **GoShell Desktop** (`VAULT_SCHEMA = 4` dibaca, ditulis 3), dengan sinkronisasi opsional lewat **Nextcloud / GoCloud** dan/atau **Google Drive (`appDataFolder`)**.

> Lisensi MIT — lihat [LICENSE](LICENSE) dan [NOTICE.md](NOTICE.md).
> Versi terbaru: **v1.2.0 (`versionCode = 120`)** · Paket: `id.my.elkhair.goshell` · Lihat [docs/STATUS.md](docs/STATUS.md).

## Fitur Utama

| Area | Isi |
|---|---|
| **Hosts & Status** | Grup, tag, warna, ikon OS, badge `TEAM`, pencarian cepat, cek status online TCP + latency (ms) |
| **Terminal SSH** | Emulasi `xterm-256color` (Termux), keyboard bawaan GoShell, baris tombol ekstra, 7 tema warna terminal, multi-tab, pinch zoom, snippet satu sentuh, jump host, proxy SOCKS5/HTTP |
| **Produktivitas Terminal** | **SudoGuard** (isi otomatis password `sudo` aman dengan verifikasi prompt & konfirmasi sesi bersarang), **Broadcast** multi-tab, **Rekaman Sesi** (`.cast`), pintasan keyboard fisik (`Ctrl+Tab`, `Ctrl+B`, `Ctrl+Shift+V`) |
| **Tablet Landscape (`≥ 840dp`)** | Split-screen terminal yang dapat digeser (*resizable*) + mode bilah ikon host ringkas (`72dp`); tata letak 2 panel di **SFTP**, **Database**, **API Client**, dan **Team** |
| **SFTP** | Jelajah, unggah banyak file, unduh (SAF), buat folder, ganti nama, hapus, serta **Editor Teks SFTP** (`≤ 1 MB`) dengan auto-upload |
| **Database** | PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse (langsung, TLS terverifikasi, atau tunnel SSH) + ekspor hasil query ke **CSV & JSON** |
| **Team (Nextcloud)** | Buat team, undang anggota (kode undangan), gabung, sinkronisasi terenkripsi (Ed25519 + X25519), peran Ketua/Admin/Anggota, review usulan, proteksi konflik record pribadi, serta penonaktifan paksa agent/X11 forwarding untuk host team |
| **API Client & Alat** | Runner & editor koleksi API (tersinkron dengan `api_store_json` GoShell Desktop), port forwarding `-L`/`-R`/`-D`, Info Server live + **Cek Pembaruan Paket**, Ping TCP, DNS, cek sertifikat TLS |
| **Keamanan** | Vault Argon2id + XChaCha20-Poly1305 (`VAULT_SCHEMA = 4` fase A), cadangan rotasi `.bak1`–`.bak5`, biometrik (Android Keystore/StrongBox), verifikasi fingerprint host (`known_hosts` tersinkron), `FLAG_SECURE`, tanpa backup cloud Android, audit log terenkripsi berantai (ekspor CSV) |

Rincian arsitektur & riwayat rilis: [docs/RANCANGAN-ANDROID.md](docs/RANCANGAN-ANDROID.md) · Kebijakan privasi & Play Store: [docs/PRIVASI-ANDROID.md](docs/PRIVASI-ANDROID.md).

## Struktur

```text
core/              goshell-core v1.2.0 (Rust): vault v4 (fase A), SSH/SFTP, forward, tools, DB, Team, sync, audit (UniFFI)
apps/android/      Aplikasi Android (Kotlin + Jetpack Compose + Material 3 + Termux terminal-emulator)
scripts/           build-core-android.ps1 (cargo-ndk + uniffi-bindgen) & skrip uji
docs/              Rancangan, status, kebijakan privasi Android, dan catatan tindak lanjut
dist/              Artefak rilis AAB, APK, aset Play Store, dan SHA256SUMS-android.txt (tidak di-commit)
```

## Development & Build (Android)

Prasyarat: Rust (`rustup` dengan target `aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`), `cargo-ndk`, Android SDK/NDK (`ndkVersion = 29.0.14206865`), JDK 17.

```powershell
# 1. Jalankan unit test Rust core (vault, team, crypto, dll.)
cd core
cargo test --lib

# 2. Build native library (.so) untuk 3 ABI + generate binding Kotlin UniFFI
powershell -ExecutionPolicy Bypass -File scripts\build-core-android.ps1 -Release -Abi arm64-v8a,armeabi-v7a,x86_64

# 3. Jalankan unit test JVM Android (termasuk 22 skenario SudoGuardTest) & build rilis AAB + APK
cd apps\android
.\gradlew.bat testDebugUnitTest bundleRelease assembleRelease
```

Untuk menandatangani rilis produksi, set environment `GOSHELL_KEYSTORE`, `GOSHELL_KEYSTORE_PASSWORD`, `GOSHELL_KEY_ALIAS`, dan `GOSHELL_KEY_PASSWORD` sebelum menjalankan Gradle.

## Lisensi

MIT — [LICENSE](LICENSE).
