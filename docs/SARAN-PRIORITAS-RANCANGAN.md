# Saran Prioritas & Rancangan — GoShell Linux (evaluasi tiga platform, Desember 2026)

Dokumen ini berisi hasil review dan evaluasi seluruh project GoShell (Windows, Android, Linux) pada 2026-12-10. Isinya:
- §1–§3: saran prioritas dan rancangan lintas platform. Bagian ini **sama** di ketiga repo.
- §4: tindakan khusus **Linux** (repo `goshell-linux`, branch `linux`).

Salinan dokumen ini ada di:
- `goshell/docs/SARAN-PRIORITAS-RANCANGAN.md` (branch `windows`)
- `goshell-android/docs/SARAN-PRIORITAS-RANCANGAN.md`

Rincian uji kompatibilitas vault ada di `docs/UJI-KOMPAT-VAULT.md` pada branch `windows`.

Status: **usulan**. Belum ada perubahan perilaku aplikasi. Diskusikan dengan pemilik proyek sebelum mengeksekusi.

## 1. Ringkasan evaluasi (2026-12-10)

Evaluasi ini mencakup ketiga project:

| Project | Repo/branch | Versi | Hasil tes |
|---|---|---|---|
| Windows | `goshell`, branch `windows` (= `main`) @ `13f0a4c` | 0.8.6 | Core 61/61 lolos, C# 89/89 lolos, Node 12/12 lolos |
| Android | `goshell-android`, branch `android` @ `c77bfd5` + working tree | 1.1.1 ter-commit, 1.1.2 belum di-commit | Core 49/49 lolos (working tree). Tes Kotlin (25 `@Test`) tidak dijalankan karena worktree sedang dipakai agen lain |
| Linux | `goshell-linux`, branch `linux` @ `065c935` | 0.8.3 (ada commit berjudul v0.8.4) | Core 64/64 + 7 tes integrasi lolos, frontend 27/27 lolos. `svelte-check` belum jalan karena `node_modules` belum dipasang |

**Yang sudah baik.**
- Vault memakai Argon2id dengan batas minimum parameter, XChaCha20-Poly1305 dan penulisan atomik.
- Nama field vault identik di ketiga core, dan `VAULT_SCHEMA = 3` di semua core.
- Rahasia di log disamarkan.
- Tautan di terminal hanya dibuka bila http/https.
- WebView/Tauri dikunci: DevTools Windows mati, CSP Linux ketat, Linux hanya punya satu capability.
- Backup Android dimatikan.
- Tidak ada rahasia asli di berkas yang dilacak git ketiga repo.

**Temuan utama lintas platform.**
1. **Tiga salinan core Rust yang bercabang.** Selisih terhadap core Windows (CRLF diabaikan):
   - Linux: `vault.rs` ±1.285 baris, `db.rs` ±955, `sync.rs` ±516. Sebagian besar karena rustfmt, sebagian karena logika berbeda.
   - Android: `db.rs` ±325, `keys.rs` ±317, `sync.rs` ±162.
   - Modul yang hanya ada di satu platform:

     | Platform | Modul khusus |
     |---|---|
     | Linux | `drive.rs`, `telnet.rs`, `recording.rs`, `sftp_resume.rs`, `sftp_tree.rs`, `forwarding_client.rs` |
     | Android | `forward.rs`, `tools.rs` |
     | Windows | `api_store.rs` (salinan identiknya juga ada di Linux) |
2. **Data vault bisa hilang diam-diam.** Uji kompatibilitas (`docs/UJI-KOMPAT-VAULT.md` di branch `windows`) menemukan dua masalah:
   - Android 1.1.1 yang sudah ter-commit membuang 6 field saat menyimpan ulang vault: `db_meta_*`, `pending_removals`, `missing_share_syncs`, `api_shared_at`, `remove_requests`.
   - Semua core membuang field yang tidak dikenalnya, padahal `schema` di data tidak naik ketika field baru ditulis.
3. **Tidak ada CI yang berjalan.** Remote-nya GitLab, tetapi workflow yang ada berbentuk `.github/workflows`. Branch `linux` tidak punya workflow sama sekali.
4. **Branch dan versi tidak seragam.**
   - `android` tertinggal 55 commit dari `main`, punya 9 commit sendiri, dan masih membawa salinan lama `apps/windows`.
   - `linux` berstruktur lain (`crates/` + `src-tauri/`).
   - Versi saat ini 0.8.6 / 1.1.2 / 0.8.3, tanpa catatan versi core mana yang dipakai.
5. **Rilis.** Installer Windows belum ditandatangani Authenticode dan belum ada pembaruan in-app. Build release Android memakai kunci debug bila keystore tidak ada. `SHA256SUMS` Linux belum ditandatangani.

## 2. Saran prioritas (lintas platform)

| # | Saran | Windows | Android | Linux | Rancangan |
|---|---|---|---|---|---|
| P1 | Rilis core yang sudah mengenal semua field (Android 1.1.2). Hentikan kehilangan data vault | acuan | **wajib dulu** | sudah sesuai | §3.1 |
| P2 | Aturan schema dan kenaikan ke schema 4 dalam dua fase. Samakan aturan `audit_key` | ✔ | ✔ | ✔ | §3.1 |
| P3 | Gerbang uji kompatibilitas vault sebelum setiap rilis yang menyentuh `model`/`vault`/`team` | pemilik skrip | dijalankan | dijalankan | §3.1, §3.3 |
| P4 | Satukan core secara bertahap: rustfmt sama, modul format dulu, lalu monorepo | rumah core | ikut | ikut | §3.2 |
| P5 | CI GitLab (`.gitlab-ci.yml`) | ✔ | ✔ | ✔ | §3.3 |
| P6 | Pengamanan rilis: tanda tangan dan pembaruan in-app | Authenticode + update | keystore wajib | tanda tangan SHA256SUMS | §3.4 |
| P7 | Paritas fitur sesuai matriks (Agen AI ke Linux, dll.) | acuan | sesuai rencana | port | §3.5 |
| P8 | Kebersihan rahasia di folder kerja | ✔ | ✔ | ✔ | §3.6 |

Urutan pengerjaan yang disarankan: **P1 → P3 → P2 → P5 → P4 → P6 → P7**. P8 bisa dikerjakan kapan saja.

## 3. Rancangan

### 3.1 Kompatibilitas vault dan schema 4

**Aturan tetap untuk ketiga core.** Aturan ini juga dicatat di `model.rs` dan dokumen agen tiap repo.

1. Setiap field baru di `VaultData` atau di record yang tersinkron (host, key, snippet, forward, DB, team, bundle) wajib:
   - memakai `#[serde(default)]`;
   - ditambahkan ke fixture `core/tests/fixtures/vault_kompat/sumber/a.json`;
   - **menaikkan `schema` data di titik tulisnya** bila versi lama yang membuang field itu akan merusak data.
2. Konstanta `VAULT_SCHEMA` adalah batas *baca*: versi berapa yang masih diterima. Nilai `d.schema` di data adalah versi yang *ditulis*. Menaikkan konstanta saja tidak melindungi apa pun.
3. `VaultTooNew` ditampilkan di semua platform sebagai pesan "Vault dibuat versi GoShell yang lebih baru — perbarui aplikasi", tanpa mengubah vault lokal.

**Kenaikan ke schema 4, dua fase.** Tujuannya supaya pengguna tidak terkunci mendadak.

| Fase | Isi | Syarat mulai |
|---|---|---|
| A — "baca dulu" | Ketiga core memakai `VAULT_SCHEMA = 4` (menerima vault schema 4), tetapi belum pernah menulis 4. Pesan `VaultTooNew` di UI sudah siap | Android 1.1.2 rilis |
| B — "tulis kemudian" | Titik tulis data baru menaikkan `d.schema = max(d.schema, 4)`: `set_db_meta`, penulisan `pending_removals`/`missing_share_syncs`/`api_shared_at`, `remove_requests`. Versi lama (Android ≤ 1.1.1) menolak vault itu alih-alih membuang datanya | Rilis fase A sudah tersedia di ketiga platform (Store, APK, .deb) dan dipakai sebagian besar pengguna |

Kenaikan memakai titik tulis, bukan "`persist` selalu menulis 4". Dengan cara ini perangkat lama hanya terkunci bila fitur baru benar-benar dipakai.

**Penyamaan perilaku merge.** Perilaku Linux dijadikan standar:
- **`audit_key`:** bila `audit_key` diambil dari remote, `local_changed = true` sehingga berkas ditulis. Saat ini Windows/Android hanya menyalinnya ke memori, sehingga kunci audit dan `recording_key()` antarperangkat bisa berbeda.
- **Pola `staged`:** `mutate`/`merge_data` bekerja pada salinan, dan data di memori baru diganti setelah `persist` berhasil.

**Jangka panjang.** Tambahkan `#[serde(flatten)] extra: serde_json::Map<String, Value>` di tingkat `VaultData`, tidak diekspor ke UniFFI. Dengan begitu blok data tingkat atas yang baru tidak hilang di versi lama. Field baru *di dalam* record tetap butuh kenaikan schema, karena merge per record mengganti record utuh.

**Gerbang uji.** `scripts\uji-kompat-vault.ps1` di repo Windows menjalankan satu fixture terhadap keempat core (Windows, Android HEAD, Android working tree, Linux). Skrip keluar dengan kode 1 bila ada field yang hilang atau hasil merge berbeda dari Windows. Skrip ini wajib dijalankan sebelum rilis yang menyentuh `model.rs`, `vault.rs`, `team.rs` atau `sync.rs`, dan nantinya dijalankan CI (§3.3).

### 3.2 Satu core bersama

**Sasaran.** Satu crate `goshell-core` di branch `main` (`core/`) yang dipakai ketiga aplikasi:
- **Windows dan Android:** lewat UniFFI (feature `uniffi`). Binding C#/Kotlin tetap dibuat oleh skrip build masing-masing.
- **Linux (Tauri):** memakai API Rust langsung sebagai path dependency (`core = { path = "../../core", default-features = false }`).
- **Modul khusus platform** dijadikan feature, atau dipindah ke core bila berguna untuk semua platform:

| Modul | Asal | Usulan |
|---|---|---|
| `telnet.rs`, `recording.rs`, `sftp_resume.rs`, `sftp_tree.rs` | Linux | Masuk core bersama (berguna untuk semua platform) |
| `drive.rs` (Google Drive multi-salinan), `forwarding_client.rs` | Linux | Bandingkan dengan `sync.rs`/forwarding Windows, ambil yang lebih lengkap |
| `forward.rs`, `tools.rs` | Android | Bandingkan dengan yang setara di Windows; yang hanya untuk Android masuk feature `android` |
| `api_store.rs` | Windows (identik di Linux) | Sudah bersama; Android ikut memakainya |

**Fase.**

| Fase | Isi | Gerbang selesai |
|---|---|---|
| F0 | `rustfmt.toml` yang sama di ketiga core, lalu satu commit "format saja" per branch. Selisih yang tersisa = perbedaan logika sungguhan | Tes ketiga core tetap lolos |
| F1 | Modul yang menentukan format dibuat identik: `model.rs`, `crypto.rs`, `vault.rs`, `team.rs`, `sync.rs`, `api_store.rs`. Termasuk perilaku Linux pada §3.1 dan schema 4 fase A | Uji kompatibilitas: keempat core identik di semua skenario |
| F2 | Modul lain digabung per modul, dengan mengambil gabungan fitur: `ssh`, `sftp`, `db`, `keys`, `validate`, `shell`, `audit`, `error` | Tes unit ketiga core lolos pada core gabungan |
| F3 | Struktur repo: monorepo `main` dengan `core/`, `apps/windows/`, `apps/android/`, `apps/linux/` (Tauri + Svelte pindah dari `goshell-linux`). Branch platform menjadi branch fitur berumur pendek yang di-merge ke `main`. Salinan `apps/windows` di branch `android` dibuang | CI (§3.3) hijau untuk ketiga aplikasi |

**Versi.** Core diberi versi sendiri (`core x.y.z`, terpisah dari versi aplikasi). `STATUS.md` tiap aplikasi mencatat versi core yang dipakai, ditambah satu matriks kompatibilitas: aplikasi × versi core × schema vault yang dibaca/ditulis.

**Risiko.**
- Perubahan signature UniFFI memengaruhi binding Windows dan Android sekaligus. Utamakan fungsi baru dan catat setiap perubahan.
- Perbedaan async/tokio antara Tauri dan UniFFI harus dicek per modul di F2.
- Selama F0–F2 ketiga salinan masih hidup. Setiap perubahan core wajib diterapkan ke ketiganya, atau dicatat sebagai utang di `STATUS.md`.

### 3.3 CI GitLab

Satu `.gitlab-ci.yml` (di `main` setelah F3; sebelum itu satu per branch):

| Job | Image/runner | Perintah |
|---|---|---|
| `core:test` | `rust:1` (Linux) | `cargo test --lib`, `cargo test --test compat_vault` |
| `core:kompat` | `rust:1` | Probe lintas core (versi Linux dari `scripts/uji-kompat-vault.ps1`). Selama core belum satu, job mengambil branch `android` dan `linux` |
| `linux:frontend` | `node:22` | `npm ci`, `npm run check`, `npm test` |
| `linux:tauri` | `rust:1` + webkit2gtk | `cargo test` di `src-tauri`, `tauri build --bundles deb` (hanya untuk tag) |
| `android:unit` | image Android SDK | `./gradlew testDebugUnitTest` |
| `windows:test` | runner Windows (bila ada) | `dotnet run --project apps/windows/GoShell.Tests`, `node …/highlight.test.js`. Bila belum ada runner Windows: job manual, dijalankan lokal dengan skrip yang sama |

**Prinsip.**
- Rahasia (OAuth client, keystore, kunci rilis) **tidak** masuk CI pada tahap awal. CI hanya menguji, sedangkan rilis tetap dibuat lokal.
- Bila kelak ditandatangani di CI, rahasia disimpan sebagai variabel *masked + protected* dan hanya tersedia untuk tag terlindungi.
- Ketersediaan runner di `gitlab.gorontaloprov.go.id` (shared/Docker/Windows) perlu dicek dulu.
- Selama CI belum ada, sediakan satu skrip lokal per repo yang menjalankan semua perintah di atas.

### 3.4 Rilis dan pembaruan

| Platform | Rancangan |
|---|---|
| Windows (installer) | **Tanda tangan Authenticode** pada installer dan `GoShell.exe`, dengan sertifikat code signing OV/EV atau layanan penandatanganan cloud. **Pembaruan in-app:** aplikasi mengambil manifest `latest.json` (versi, URL, SHA-256) beserta tanda tangan `ssh-ed25519` (namespace yang sudah dipakai `release.rs`). Tanda tangan diverifikasi dengan `verify_release_signature` di core, SHA-256 installer dicocokkan, lalu installer dijalankan. Tanpa tanda tangan yang valid, pembaruan tidak ditawarkan |
| Windows (Store) | `StoreContext.GetAppAndOptionalStorePackageUpdatesAsync`, lalu `RequestDownloadAndInstallStorePackageUpdatesAsync`. Aplikasi memilih jalur ini bila berjalan sebagai paket MSIX |
| Android | Build `release` **gagal** bila `GOSHELL_KEYSTORE_*` tidak ada (bukan diam-diam memakai kunci debug). Versi dan tag `android-vx.y.z` dicatat di `STATUS.md` |
| Linux | `SHA256SUMS-linux.txt` ditandatangani (`ssh-keygen -Y sign` dengan kunci rilis dan namespace yang sama), dan aplikasi Linux memakai pemeriksaan yang sama dengan Windows. Repositori APT opsional |

### 3.5 Paritas fitur

| Fitur | Windows | Android | Linux | Rencana |
|---|---|---|---|---|
| Agen AI (tab Claude Code/Codex/Antigravity, `goshell-bridge`, kebijakan perintah) | ✅ 0.8.5–0.8.6 | rencana remote lewat SSH | ⬜ | `RENCANA-AGEN-AI.md` §0.2 (repo Windows). Pengaman 0.8.5 (karakter tersembunyi, `SecretRedact`, kelas "tidak pasti", server non-POSIX ditolak) ikut di-port |
| API Client lanjutan (folder, auth, script, WebSocket, runner, mTLS) | ✅ | tidak direncanakan | baca/simpan aman (format dijaga core) | Linux: tampilkan bertahap |
| Diagram DB (`db_meta_json`) | ✅ | 1.1.2 (working tree) | ✅ | Ikut schema 4 fase B |
| Team 5 tab dan permintaan keluarkan anggota | ✅ | 1.1.2 (working tree) | ✅ | — |
| SFTP antar server, auto-reconnect | ✅ 0.8.4 | — | ✅ (commit v0.8.4) | — |

Matriks ini diperbarui setiap rilis. Fitur yang menambah data tersinkron wajib mengikuti §3.1.

### 3.6 Kebersihan rahasia

- Cabut client OAuth lama `client_secret_1070260562145-*` di Google Cloud Console, lalu hapus berkasnya dari `D:\claude\shell`. Yang dipakai adalah `goshell-google-oauth.env`.
- Cadangkan kunci rilis (`goshell-release-key`) dan keystore Android secara offline dan terenkripsi.
- Pertimbangkan memindahkan berkas rahasia ke luar folder kerja yang dibuka agen, lalu mengarahkan skrip build lewat variabel lingkungan.
- Tetap berlaku: jangan commit `*.env`, `client_secret_*.json`, `google-services.json`, keystore, kunci rilis; stage berkas satu per satu.

## 4. Tindakan khusus Linux

Core Linux sudah **identik dengan Windows** dalam format dan aturan merge (uji 2026-12-09). Beberapa perilakunya diusulkan menjadi standar ketiga platform.

| # | Tindakan | Prioritas | Catatan |
|---|---|---|---|
| L1 | Pertahankan perilaku yang menjadi standar, dan beri tes bila belum ada | P2 | (a) `audit_key` dari remote → `local_changed`, (b) pola `staged` di `mutate`/`merge_data`, (c) berkas sementara unik + izin 0600/0700, (d) unduh semua salinan Drive bernama sama (`download_all`). **Tes ditambahkan 2026-12-10** (lihat `CHANGELOG.md`). Nama sementara tetap di `export_known_hosts_file` dan ekspor CSV audit diperbaiki (`audit::write_private_atomic`). **Windows & Android menyusul 2026-12-10** (belum di-commit): `persist`/`persist_with` menulis `<vault>.<uuid>.tmp` dan ekspor memakai `write_private_atomic` salinan dari core Linux. Windows di working tree branch `windows` (core 63/63, `docs/STATUS.md`); Android di worktree `goshell-android-tulis-atomik` branch `perbaikan/tulis-atomik-core` dari `android@c77bfd5` (terpisah dari perubahan Android yang belum di-commit). Uji kompatibilitas vault tidak berubah (6 masalah lama dari Android 1.1.1). Core Android belum transaksional (pola `staged` (b) belum ada) |
| L2 | Schema 4 fase A lalu fase B, bersama Windows dan Android (§3.1). Pesan `VaultTooNew` di UI Svelte | P2 | **Fase A selesai di Linux 2026-12-10:** `VAULT_SCHEMA = 4`, titik tulis memakai `SCHEMA_KNOWN_HOSTS`/`SCHEMA_TEAM` (= 3) seperti core Windows 1.2.0; tes `fase_a_*` dan `tests/compat_vault.rs` + fixture disalin dari Windows (11/11 lulus); pesan `VaultTooNew` seragam di UI. Android belum (masih `VAULT_SCHEMA = 3`). Fase B menunggu rilis fase A tersebar di ketiga platform. **Fase B di Linux 2026-12-11:** `SCHEMA_DB_META` dan `SCHEMA_TEAM_SYNC` (= 4), tes `fase_b_*`; Windows dan Android menyusul dengan perubahan yang sama |
| L3 | Jalankan `scripts\uji-kompat-vault.ps1` (repo Windows) sebelum rilis yang menyentuh `model.rs`/`vault.rs`/`team.rs`/`sync.rs` | P3 | `api_store.rs` tetap wajib identik dengan Windows (`ARSITEKTUR-LINUX.md` §5). **2026-12-10:** Linux identik dengan Windows 0.8.7 di semua skenario; 6 masalah tersisa ada di Android |
| L4 | F0 penyatuan core: `rustfmt.toml` yang sama dengan Windows, lalu satu commit "format saja". Saat ini sebagian besar selisih ±1.285 baris di `vault.rs` hanyalah format | P4 | §3.2. **Koreksi 2026-12-10:** Windows ternyata tidak punya `rustfmt.toml` dan core-nya belum di-`cargo fmt`. Diukur: selisih Windows↔Linux (semua berkas core kecuali `api_store.rs`) 5.707 baris; bila keduanya dirapikan 3.649 (`vault.rs` 1.575 → 1.057, sisanya logika sungguhan). **Linux selesai:** `crates/goshell-core/rustfmt.toml` (`edition = "2024"`) + commit format saja; `api_store.rs` sengaja belum dirapikan agar tetap identik dengan Windows. Menunggu: Windows & Android memasang `rustfmt.toml` yang sama di `core/` lalu commit format saja, setelah working tree core masing-masing bersih |
| L5 | Usulkan modul Linux masuk core bersama: `telnet.rs`, `recording.rs`, `sftp_resume.rs`, `sftp_tree.rs`. `drive.rs` dan `forwarding_client.rs` dibandingkan dengan yang setara di Windows | P4 | F3: aplikasi pindah ke `main/apps/linux`, core memakai path dependency. **Usulan ditulis 2026-12-11:** `docs/USULAN-CORE-BERSAMA-L5.md` (telnet dan sftp_tree/sftp_resume dipindah setelah `sftp.rs` disamakan; recording ditunda karena format berbeda dari `.gslog` Windows; forwarding_client tetap `cfg(unix)`). **Temuan:** tata letak Google Drive Linux (snapshot `goshell-vault-*.goshell`) tidak kompatibel dengan `vault.goshell` tunggal Windows/Android, jadi sinkronisasi Drive lintas platform tidak berjalan. **Diperbaiki di Linux 2026-12-11** (langkah 1 §3: `vault.goshell` selalu head, ditimpa hasil gabungan, tidak di-prune) |
| L6 | Rapikan versi: ada commit `12d95a8` berjudul "feat(v0.8.4)", tetapi `package.json`/`Cargo.toml`/`tauri.conf.json` masih 0.8.3. Naikkan bersama ketiga berkas dan catat di `CHANGELOG.md` | P5 | **Selesai 2026-12-10:** tidak ada rilis 0.8.4; isi `12d95a8` termasuk 0.8.3-linux (tag `065c935`), dicatat di `CHANGELOG.md` |
| L7 | Tes frontend: `npm ci` agar `npm run check` (svelte-check) bisa jalan. `npm test` memakai glob `tests/*.test.mjs` yang tidak diekspansi di PowerShell Windows (hasilnya kosong). Pakai daftar berkas eksplisit atau runner glob Node | P5 | **Selesai 2026-12-10:** glob dikutip agar diekspansi Node (`node --test "tests/*.test.mjs"`); `npm ci`, `npm test` 27/27, `npm run check` 0 error |
| L8 | `.gitlab-ci.yml` di branch `linux`: `core:test`, `linux:frontend`, `linux:tauri` (build `.deb` hanya untuk tag) | P5 | **2026-12-10:** `.gitlab-ci.yml` dibuat (`core:test`, `linux:frontend`, `linux:tauri`; tanpa build `.deb` karena butuh rahasia). Runner GitLab belum dicek; `core:kompat` belum |
| L9 | Tanda tangani `dist-deb/SHA256SUMS-linux.txt` dengan kunci rilis (`ssh-keygen -Y sign`) dan pakai pemeriksaan yang sama untuk cek update | P6 | §3.4. **2026-12-10:** `scripts/rilis-linux.mjs` membuat `SHA256SUMS-linux.txt.sig` + `latest-linux.json` (envelope updater), diuji Node ↔ Rust. Belum: kunci rilis Ed25519 Linux |
| L10 | Port Agen AI sesuai `RENCANA-AGEN-AI.md` §0.2 (repo Windows), termasuk pengaman 0.8.5 (karakter tersembunyi ditolak, penyaring rahasia output, kelas "tidak pasti", server non-POSIX ditolak) | P7 | Konfigurasi agen personal, tidak masuk `TeamBundle`. **2026-12-10 bagian 1 selesai:** kebijakan, pengaman 0.8.5, dan penyaring rahasia di core (`crates/goshell-core/src/ai/`, tes sama dengan C#). **Bagian 2 selesai:** bridge Unix socket + `SO_PEERCRED` + rantai `/proc` (`src-tauri/src/agent/`), `crates/goshell-bridge`. **Bagian 3 selesai:** hub eksekusi (`agent/hub.rs`, `stream.rs`, `glue.rs`), tersambung ke sesi terminal. **Bagian 4 selesai:** peluncur claude/codex/agy (`agent/launcher.rs`), bridge ikut dipaket. **Bagian 5 selesai — L10 tuntas:** UI (halaman Agen AI, kartu persetujuan, tab server berdampingan, tombol kembalikan/batalkan di bilah tab). Belum diuji dengan CLI agen sungguhan |
| L12 | Paritas fungsi core dengan Windows: fungsi yang ada di core Windows tetapi belum di Linux | P7 | **2026-12-10** (belum di-commit): `DbSession::can_cancel`/`cancel` (kueri dihentikan di server lewat `pg_cancel_backend`/`KILL QUERY`/interrupt SQLite; `db_cancel` memakainya, token lama jadi cadangan), `table_ddl` (DDL asli MySQL/MariaDB & SQLite) dan `foreign_keys` (PostgreSQL lewat `pg_constraint` agar FK komposit benar, MySQL/MariaDB, SQL Server, SQLite) di-port; tab Struktur menampilkan DDL dari server dan daftar Relasi. `supply_next_otp` sengaja tidak di-port: broker autentikasi interaktif Linux sudah menanyakan setiap prompt ke UI. Belum: uji pembatalan pada server PostgreSQL/MySQL sungguhan, UI diagram ERD |
| L11 | Pecah komponen besar saat menyentuhnya | perapian | `DatabaseWorkspace.svelte` (3.215 baris), `App.svelte` (2.254), `TeamPage.svelte` (1.673), `src-tauri/src/api.rs` (1.540) |

**Yang sudah baik:**
- CSP Tauri ketat (`script-src 'self'`, `object-src`/`frame-src 'none'`, `connect-src` hanya IPC).
- Hanya satu capability (`main`, window `main`).
- Vault ditulis atomik dengan izin 0600.
- `gen/schemas/acl-manifests.json` tidak di-commit.

**Status tes saat evaluasi:** core 64/64 + 7 tes integrasi, frontend 27/27.
