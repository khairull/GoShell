# Status Implementasi — GoShell Android v1.3.2

Diperbarui: **2026-12-15** · Branch: `android` · Versi kerja: `1.3.2` (`versionCode = 132`, belum ditandai) · Tag terakhir: `android-v1.1.1` · Crate `goshell-core`: `1.3.2`

Legenda: ✅ selesai & teruji · 🟡 terkompilasi, belum diuji penuh di semua skenario · ⬜ belum dikerjakan

> **v1.3.2 — skrinsut tahap 4 (2026-12-14, mengikuti Windows; format `.gsshot` identik):** core `shot.rs` (`299ccf4`, enkripsi AES-256-GCM per blok, kunci HMAC dari kunci rekaman vault; interop dua arah dengan `ShotFile.cs` Windows terverifikasi). Aplikasi: ikon kamera di bilah atas setiap layar (ketuk = potret, tekan lama = menu Galeri); di Terminal memotret `TerminalView` + teks layar yang disaring `SecretRedact` (port Windows). Galeri (Pengaturan → Skrinsut, atau toast "Galeri"): grid per hari, penampil + catatan + salin teks, bagikan PNG (peringatan tidak terenkripsi), hapus, penyunting samarkan/potong yang selalu menyimpan salinan baru terenkripsi, dan laporan sederhana (laporan.html + laporan.md + bahan.md + gambar/ → .zip). Masa simpan (bawaan 90 hari) & batas total (bawaan 1 GB) dibersihkan sekali tiap buka vault. Audit: `screenshot.take/redact/export/delete/cleanup`, `report.create`. FLAG_SECURE tetap aktif (perekaman lewat graphics layer Compose; dialog tidak ikut terpotret). Tes `ShotsLogicTest` 6/6; uji emulator API 35: potret tampilan & terminal, berkas `GSSH` terenkripsi, galeri, samarkan, laporan .zip + lembar bagikan. Rilis 1.3.2: native 3 ABI dibangun ulang, `testReleaseUnitTest` 35/35, `GoShell-1.3.2-Android.aab` (69.3 MB) & `.apk` (75.6 MB) bertanda tangan CN=GoShell (sertifikat sama), checksum di `dist/SHA256SUMS-android.txt`. Belum diuji di perangkat fisik.

> **v1.3.2 — auto-isi sudo untuk sudo-rs (2026-12-14, mengikuti Windows `35883af`):** Ubuntu 25.10+/26.04 memakai sudo-rs dengan prompt `[sudo: authenticate] Password:` (tanpa nama user), sehingga `SudoGuard` sebelumnya tidak mengisi password. Regex prompt eksplisit kini menerima penanda `[sudo: authenticate]`; isi otomatis bila dari prompt asli, tidak bersarang, dan (nama user cocok **atau** penanda sudo-rs); `Password for <user lain>` → OTHER_USER; prompt asing/bersarang → CONFIRM. Pesan gagal sudo-rs (`Authentication failed`, `incorrect authentication attempts`) menghentikan isi ulang. Tes `SudoGuardTest` 26/26 (4 skenario sudo-rs baru), `RevealGuardAndCliTest` 3/3.

> **✅ v1.3.2 (2026-12-15; permintaan pengguna 2026-12-12) — layar Pengaturan → Tentang:**
> - Tampilkan **versi rilis Play Store**: `versionName` + `versionCode` dari `PackageInfo` (mis. `Versi 1.3.1 (131)`; `longVersionCode` di API 28+). Kini tampil `Versi 1.3.1 (131)`.
> - Tampilkan **versi core**: `uniffi.goshell_core.coreVersion()` → baris `Core 1.3.2` di bawah versi.

> **v1.3.1 — standar penulisan berkas di core (2026-12-11, dari branch `perbaikan/tulis-atomik-core` `f7267cb`, mengikuti core Linux `61cc91c`):**
> - `core/src/vault.rs` `persist`: vault tidak lagi ditulis ke `vault.tmp` bernama tetap, tetapi ke `<vault>.<uuid>.tmp` (`create_new`, 0600, folder vault 0700, `sync_all`), lalu rename; berkas sementara dihapus bila tulis/rename gagal. Berkas vault diset 0600 setelah rename.
> - `core/src/audit.rs` `write_private_atomic` (disalin dari core Linux) dipakai `write_csv` (ekspor CSV audit) dan `vault.rs` `export_known_hosts_file`: `.<nama>.<uuid>.tmp`, 0600, `sync_all`, rename.
> - Tes baru `audit::tests::tulis_atomik_privat` dan `vault::tests::simpan_gagal_tanpa_sisa_tmp`; Signature UniFFI tidak berubah. Verifikasi di atas v1.3.0: `cargo test --lib` 62/62 (`--test-threads=4`), `compat_vault` 11/11, `known_hosts_vault`, `team_nextcloud` & `sync_nextcloud` lulus.
> - Belum: core Android belum transaksional seperti Windows/Linux. Bila penulisan gagal, data di memori tetap sudah berubah. Native 3 ABI dibangun ulang; `testReleaseUnitTest` 25/25; build rilis bertanda tangan (sertifikat sama dengan 1.1.x, `apksigner` v2 OK): `GoShell-1.3.1-Android.aab` (`68.9 MB`) & `GoShell-1.3.1-Android.apk` (`75.3 MB`); checksum di `dist/SHA256SUMS-android.txt`. Belum dipasang di perangkat.

> **Evaluasi tiga platform (2026-12-10):** saran prioritas & rancangan, termasuk tindakan khusus Android (rilis 1.1.2 agar field vault tidak hilang, schema 4, keystore wajib) ada di [SARAN-PRIORITAS-RANCANGAN.md](SARAN-PRIORITAS-RANCANGAN.md).

> **v1.3.0 — schema 4 fase B (2026-12-11, core `6e83a2d`, mengikuti Windows `bb4a914` / Linux `297ea2f`):** `SCHEMA_DB_META = 4` (`set_db_meta`) dan `SCHEMA_TEAM_SYNC = 4` (`mark_team_sync`: `api_shared_at` dari paket Ketua, `team_set_api_shared`, `pending_removals` oleh Admin, `missing_share_syncs`); operasi lain tetap menulis ≤ 3. Vault yang ditulis versi ini **tidak bisa dibuka Android ≤ 1.1.2** (dan Windows < 0.9.0 / Linux < 0.8.4) — perangkat uji A10s & Tab A11+ sudah 1.2.0 sebelum rilis ini. Tes `fase_b_*` menggantikan `fase_a_*`. Verifikasi: `cargo test --lib` 60/60 (`--test-threads=4`), `compat_vault` 11/11, `known_hosts_vault`, `team_nextcloud` & `sync_nextcloud` lulus. Uji lintas core (sesi Windows, `uji-kompat-vault.ps1`) Windows 1.3.0 / Android `6e83a2d` / Linux 0.8.6: **0 masalah**. Native 3 ABI dibangun ulang; `testReleaseUnitTest` 25/25; build rilis bertanda tangan (sertifikat sama dengan 1.1.x, `apksigner` v2 OK): `GoShell-1.3.0-Android.aab` (`68.9 MB`) & `GoShell-1.3.0-Android.apk` (`75.3 MB`); checksum di `dist/SHA256SUMS-android.txt`.

> **Ringkasan verifikasi v1.2.0 (2026-12-11, core `1e8beb4`):**
> - **Schema vault 4 fase A** (mengikuti Windows `419d0be`): `VAULT_SCHEMA = 4` sebagai batas **baca**; titik tulis tetap menulis 3 (`SCHEMA_KNOWN_HOSTS` di `push_known_host`, `SCHEMA_TEAM` di `ensure_identity`) + const assert. Fase B (menulis 4) baru setelah fase A tersebar di ketiga platform.
> - **Sync Google Drive langkah 2** (mengikuti Windows `f2c621b`): sebelum menimpa `vault.goshell`, core mendaftar `appDataFolder`, lalu mengunduh & menggabungkan semua *head* snapshot `goshell-vault-*.goshell` dari GoShell Linux (hanya dibaca, tidak pernah ditulis/dihapus). Galat Google Drive menyertakan alasan (`accessNotConfigured`, `insufficientPermissions`).
> - `merge`: `audit_key` dari remote langsung disimpan (`local_changed`); `adopt_remote` menolak vault schema terlalu baru sebelum kunci diganti. Pesan `VaultTooNew` di UI menyebut versi schema dan bahwa vault lokal tidak diubah.
> - Verifikasi: `cargo test --lib` 58/58 (3 tes server Drive tiruan), `compat_vault` 11/11, `team_nextcloud` & `sync_nextcloud` lulus; uji lintas core `scripts\uji-kompat-vault.ps1` (repo Windows) Windows 1.2.0 / Android `1e8beb4` / Linux 0.8.5: **0 masalah kompatibilitas**; native library 3 ABI + binding dibangun ulang; Gradle `testDebugUnitTest` 25/25 & `assembleDebug` berhasil. Build rilis bertanda tangan (sertifikat sama dengan 1.1.x, `apksigner` v2 terverifikasi, 3 ABI): `GoShell-1.2.0-Android.aab` (`68.9 MB`) & `GoShell-1.2.0-Android.apk` (`75.3 MB`); `testReleaseUnitTest` 25/25; checksum di `dist/SHA256SUMS-android.txt`.

> **Ringkasan verifikasi v1.1.2 (2026-12-11):**
> - Core `team.rs` setara branch `windows` sebelum schema 4 fase A (`419d0be^`, Windows 0.8.7): sync Team dua arah (`apply_master_bundle(merge)`, `local_is_newer`, `keep_absent`, `api_shared_at`), pencabutan akses (`remove_requests`, `pending_removals`, `missing_share_syncs`/`REVOKE_AFTER_MISSING = 3`, `purge_team_local`), `team_dissolve(delete_assets)` & `TeamSyncReport.revoked_teams`. Satu-satunya beda: galat 429 GoCloud dipetakan ke `CoreError::Cloud` (Android belum punya varian `RateLimited`).
> - Field vault baru `db_meta_json`/`db_meta_updated_at` (ikut sync, terbaru menang) + `Vault::verify_password` — field Windows tidak lagi terbuang saat Android menyimpan vault.
> - Rust core: `cargo test --lib` **49/49 lulus**; e2e `tests/team_nextcloud.rs` (Ketua/Admin/anggota, cabut, bubar — disalin dari Windows) dan `tests/sync_nextcloud.rs` **lulus** dengan mock `scripts/test-nextcloud-mock.py` versi Windows (multi-user + OCS Share).
> - Native library `libgoshell_core.so` dibangun ulang (rilis, 3 ABI: `arm64-v8a`, `armeabi-v7a`, `x86_64`) + binding Kotlin dibuat ulang (`scripts/build-core-android.ps1 -Release`). Gradle `testDebugUnitTest` lulus (`SudoGuardTest` 22/22, `RevealGuardAndCliTest` 3/3) dan `assembleDebug` berhasil. Build rilis bertanda tangan (`CN=GoShell, O=eLKhair dev, C=ID`, sertifikat sama dengan 1.1.1): `GoShell-1.1.2-Android.aab` (`68.8 MB`) & `GoShell-1.1.2-Android.apk` (`75.2 MB`, 3 ABI, skema v2 terverifikasi `apksigner`); checksum di `dist/SHA256SUMS-android.txt`. Uji di perangkat **belum**.

> **Ringkasan verifikasi v1.1.1 (`ca85a9c`):**
> - Rust core: `vault::tests` (11/11 lulus) + `team::tests::data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11` (lulus); native library `libgoshell_core.so` dibangun rilis LTO untuk 3 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`).
> - Android JVM unit test: `SudoGuardTest` **22/22 skenario lulus** (`0 failures`, 0.132s).
> - Build rilis bertanda tangan (`CN=GoShell, O=eLKhair dev, C=ID`): `GoShell-1.1.1-Android.aab` (`68.2 MB`) & `GoShell-1.1.1-Android.apk` (`72.8 MB`).
> - Terpasang & diuji langsung via ADB di **Galaxy Tab A11+ (`SM-X230`)** dan **Galaxy A10s (`SM-A107F`, 32-bit `armeabi-v7a`)**.

## Fondasi, Vault & Sinkronisasi

| Fitur | Status | Catatan |
|---|---|---|
| Vault terenkripsi `GOSH` Argon2id + XChaCha20-Poly1305 (`VAULT_SCHEMA = 4`, fase B: `db_meta` & field Team sinkron menulis 4) | ✅ | Kompatibel dua arah dengan Windows 1.2.0 & Linux 0.8.5 (uji lintas core 2026-12-11) |
| Cadangan vault otomatis berotasi (`.bak1`–`.bak5`, maks. 1×/60 dtk) | ✅ | `core/src/vault.rs` |
| Buka vault dengan biometrik (Android Keystore / StrongBox) & kunci otomatis | ✅ | 60 dtk latar (5 mnt saat dialog sistem), 5 mnt idle |
| Sync Nextcloud / GoCloud (Login Flow v2, default server `https://`, nama lengkap/email OCS API) | ✅ | `nextcloud_user_profile` + `SyncManager.kt` |
| Sync Google Drive (`appDataFolder` via Google Identity Services) | ✅ | Project `625349121618` (*In production*), semua SHA-1 Play & rilis terdaftar; pesan galat `ApiException` jelas; sejak `1e8beb4` ikut menggabung snapshot `goshell-vault-*.goshell` GoShell Linux (diuji dengan server Drive tiruan) |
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
| Manajemen Team via Nextcloud (Ketua / Admin / Anggota, review usulan, proteksi data pribadi) | ✅ | `core/src/team.rs` (setara Windows 0.8.7, sebelum schema 4) + `TeamScreen.kt`; sync dua arah, Admin mengeluarkan anggota (dieksekusi Ketua), pencabutan akses otomatis, bubarkan dengan pilihan aset + daftar kredensial untuk dirotasi; `agent_forwarding` & `x11_forwarding` dipaksa mati untuk host team |
| API Client ringan (koleksi & environment `api_store_json` dari Desktop) | ✅ | `ApiClientScreen.kt` (2 panel di tablet) |
| Klien Database (7 engine + SQLite) + ekspor CSV & JSON | ✅ | `DatabaseScreen.kt` (2 panel di tablet) |
| Info Server live + Cek Pembaruan Paket Server Linux | ✅ | `ServerInfoScreen.kt` (`check_server_updates`); v1.1.2: semua distro (apt/dnf/yum/zypper/pacman/apk/xbps/pkg), status "Data lama", "Cek gagal", "Tidak didukung" |
| Lihat kata sandi tersimpan dengan verifikasi (RevealGuard) | 🟡 | `core/RevealGuard.kt` + `SecretField` di `HostEditor`/`DatabaseScreen`; biometrik/PIN perangkat atau master password (`verify_password`), durasi 15 dtk–15 mnt di Pengaturan, dicabut saat vault dikunci, 5× salah = jeda 30 dtk, audit `secret.reveal`; unit test JVM, belum diuji di perangkat |
| Kamus CLI & shortcut terminal (bawaan + kustom) | 🟡 | `core/CliDictionary.kt` (port `CliDictionary.cs`, notasi `KeySequence`) + dialog di toolbar terminal; unit test JVM, belum diuji di perangkat |
| Port Forwarding (`-L`, `-R`, `-D`) & Alat Jaringan (TCP ping, DNS, cek TLS) | ✅ | `ForwardsScreen.kt`, `ToolsScreen.kt` |

## Riwayat Tag Rilis Android

| Tag | Versi | `versionCode` | Ringkasan |
|---|---|---|---|
| — | `1.0.0` | `100` | Rilis produksi pertama (vault v2, SSH/SFTP, Forward, DB, Alat, GoCloud/Google) |
| `android-v1.0.1` | `1.0.1` | `101` | Perjelas kode status & diagnostik galat otorisasi Google Drive |
| — | `1.0.2` | `102` | Vault skema v3, cadangan `.bak1`–`.bak5`, desain ulang login, split tablet *resizable*, proporsi ikon `#` |
| `android-v1.1.0` | `1.1.0` | `110` | Team, Editor SFTP, API Client, DB ekspor CSV/JSON, Status Online Host, Cek Update Server, Tema Terminal, Broadcast, Session Recorder, Full Name/Email Nextcloud |
| `android-v1.1.1` | `1.1.1` | `111` | Pengaman `SudoGuard` (+ 22 unit test JVM), proteksi data Team & forwarding (`team.rs` v0.7.7), crate `1.1.1`, timeout test Nextcloud 30 dtk |
| — (belum ditandai) | `1.1.2` | `112` | Port Team Windows ≥ 0.8.2 (sync dua arah, pencabutan akses, bubarkan + aset), field `db_meta_*`, `verify_password` + lihat kata sandi terverifikasi, Kamus CLI, cek update server semua distro, teks "GoCloud/Nextcloud", tes e2e Team |
| — (belum ditandai) | `1.2.0` | `120` | Schema vault 4 fase A (baca 4, tulis 3), sync Google Drive menggabung snapshot GoShell Linux, `audit_key` remote langsung disimpan, pesan `VaultTooNew` lebih jelas, crate `1.2.0` |
| — (belum ditandai) | `1.3.0` | `130` | Schema vault 4 fase B: `set_db_meta` & field Team sinkron (`api_shared_at`, `pending_removals`, `missing_share_syncs`) menulis 4; vault tidak bisa dibuka Android ≤ 1.1.2; crate `1.3.0` |
| — (belum ditandai) | `1.3.1` | `131` | Penulisan berkas atomik: vault ke `<vault>.<uuid>.tmp` (0600, `sync_all`, rename), ekspor CSV audit & known_hosts via `write_private_atomic`; crate `1.3.1` |
| — (belum ditandai) | `1.3.2` | `132` | Skrinsut terenkripsi `.gsshot` (galeri, samarkan/potong, laporan .zip), auto-isi sudo-rs, Tentang menampilkan versionCode & versi core; crate `1.3.2` |
