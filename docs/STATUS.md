# Status Implementasi — GoShell Android v1.1.1

Diperbarui: **2026-11-30** · Branch: `android` · Tag terakhir: `android-v1.1.1` (`versionCode = 111`) · Crate `goshell-core`: `1.1.1`

Legenda: ✅ selesai & teruji · 🟡 terkompilasi, belum diuji penuh di semua skenario · ⬜ belum dikerjakan

> **Ringkasan verifikasi v1.1.1 (`ca85a9c`):**
> - Rust core: `vault::tests` (11/11 lulus) + `team::tests::data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11` (lulus); native library `libgoshell_core.so` dibangun rilis LTO untuk 3 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`).
> - Android JVM unit test: `SudoGuardTest` **22/22 skenario lulus** (`0 failures`, 0.132s).
> - Build rilis bertanda tangan (`CN=GoShell, O=eLKhair dev, C=ID`): `GoShell-1.1.1-Android.aab` (`68.2 MB`) & `GoShell-1.1.1-Android.apk` (`72.8 MB`).
> - Terpasang & diuji langsung via ADB di **Galaxy Tab A11+ (`SM-X230`)** dan **Galaxy A10s (`SM-A107F`, 32-bit `armeabi-v7a`)**.

## Fondasi, Vault & Sinkronisasi

| Fitur | Status | Catatan |
|---|---|---|
| Vault terenkripsi `GOSH` Argon2id + XChaCha20-Poly1305 (`VAULT_SCHEMA = 3`) | ✅ | Kompatibel penuh dua arah dengan GoShell Desktop v0.6.2–0.7.7 |
| Cadangan vault otomatis berotasi (`.bak1`–`.bak5`, maks. 1×/60 dtk) | ✅ | `core/src/vault.rs` |
| Buka vault dengan biometrik (Android Keystore / StrongBox) & kunci otomatis | ✅ | 60 dtk latar (5 mnt saat dialog sistem), 5 mnt idle |
| Sync Nextcloud / GoCloud (Login Flow v2, default server `https://`, nama lengkap/email OCS API) | ✅ | `nextcloud_user_profile` + `SyncManager.kt` |
| Sync Google Drive (`appDataFolder` via Google Identity Services) | ✅ | Project `625349121618` (*In production*), semua SHA-1 Play & rilis terdaftar; pesan galat `ApiException` jelas |
| Audit log terenkripsi berantai + ekspor CSV | ✅ | Mencatat `ssh.open.android`, `sync.*`, `sudo.autofill`, `team.skip_conflict`, dll. |

## Terminal & Pengaman `sudo`

| Fitur | Status | Catatan |
|---|---|---|
| Emulasi `xterm-256color`, multi-tab, pinch zoom, snippet, jump host, proxy SOCKS5/HTTP | ✅ | `SshTermSession.kt`, `TerminalScreen.kt` |
| Keyboard bawaan GoShell + baris tombol ekstra + deteksi keyboard fisik | ✅ | Pintasan fisik: `Ctrl+Tab`, `Ctrl+B`, `Ctrl+Shift+V` |
| 7 Tema warna terminal (tersinkron via `Host.terminalTheme`) | ✅ | `TerminalThemes.kt` + pilih di `HostEditor` & toolbar terminal |
| **SudoGuard** (auto-isi password `sudo` aman + anti prompt palsu/nested SSH) | ✅ | Port penuh `SudoGuard.cs` Windows; **22/22 unit test JVM lulus** (`SudoGuardTest.kt`) |
| Broadcast perintah multi-tab | ✅ | Toggle di toolbar terminal saat sesi > 1; tiap sesi melacak `SudoGuard` sendiri |
| Rekaman sesi terminal asciicast v2 (`.cast`) + bagikan via `FileProvider` | ✅ | Tersedia di toolbar terminal tablet |

## Tablet Landscape (`≥ 840dp`) & UI

| Fitur | Status | Catatan |
|---|---|---|
| Halaman login responsif (2 kolom di tablet lanskap, 1 kolom kartu di HP) | ✅ | `UnlockScreen.kt` |
| Split-screen terminal *resizable* + mode bilah ikon host ringkas (`72dp`) | ✅ | `MainActivity.kt` + `CompactHostsRail` di `HostsScreen.kt` |
| Tata letak 2 panel di SFTP, Database, API Client, dan Team | ✅ | Otomatis aktif pada layar `≥ 840dp` |
| Proporsi ikon aplikasi adaptif (`#` 70% di *safe zone*) + Tentang tanpa teks `core` | ✅ | `mipmap-*/ic_launcher_*.png`, `SettingsScreen.kt` |

## Alat Kerja & Kolaborasi

| Fitur | Status | Catatan |
|---|---|---|
| Daftar Host + Status Online (TCP ping + ms) + badge `TEAM` | ✅ | `HostsScreen.kt` (`netTcpProbe`) |
| SFTP + Editor Teks Auto-Upload (`≤ 1 MB`) | ✅ | `SftpScreen.kt` (2 panel di tablet) |
| Manajemen Team via Nextcloud (Ketua / Admin / Anggota, review usulan, proteksi data pribadi) | ✅ | `core/src/team.rs` (v0.7.7) + `TeamScreen.kt`; `agent_forwarding` & `x11_forwarding` dipaksa mati untuk host team |
| API Client ringan (koleksi & environment `api_store_json` dari Desktop) | ✅ | `ApiClientScreen.kt` (2 panel di tablet) |
| Klien Database (7 engine + SQLite) + ekspor CSV & JSON | ✅ | `DatabaseScreen.kt` (2 panel di tablet) |
| Info Server live + Cek Pembaruan Paket Server Linux | ✅ | `ServerInfoScreen.kt` (`check_server_updates`) |
| Port Forwarding (`-L`, `-R`, `-D`) & Alat Jaringan (TCP ping, DNS, cek TLS) | ✅ | `ForwardsScreen.kt`, `ToolsScreen.kt` |

## Riwayat Tag Rilis Android

| Tag | Versi | `versionCode` | Ringkasan |
|---|---|---|---|
| — | `1.0.0` | `100` | Rilis produksi pertama (vault v2, SSH/SFTP, Forward, DB, Alat, GoCloud/Google) |
| `android-v1.0.1` | `1.0.1` | `101` | Perjelas kode status & diagnostik galat otorisasi Google Drive |
| — | `1.0.2` | `102` | Vault skema v3, cadangan `.bak1`–`.bak5`, desain ulang login, split tablet *resizable*, proporsi ikon `#` |
| `android-v1.1.0` | `1.1.0` | `110` | Team, Editor SFTP, API Client, DB ekspor CSV/JSON, Status Online Host, Cek Update Server, Tema Terminal, Broadcast, Session Recorder, Full Name/Email Nextcloud |
| `android-v1.1.1` | `1.1.1` | `111` | Pengaman `SudoGuard` (+ 22 unit test JVM), proteksi data Team & forwarding (`team.rs` v0.7.7), crate `1.1.1`, timeout test Nextcloud 30 dtk |
