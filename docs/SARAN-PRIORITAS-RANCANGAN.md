# Saran Prioritas & Rancangan — GoShell (evaluasi tiga platform, Desember 2026)

Dokumen ini berisi hasil review dan evaluasi seluruh project GoShell (Windows, Android, Linux) pada 2026-12-10. Isinya:
- §1–§3: saran prioritas dan rancangan lintas platform. Bagian ini **sama** di ketiga repo.
- §4: tindakan khusus **Windows** (repo `goshell`, branch `windows`).

Salinan dokumen ini ada di:
- `goshell-android/docs/SARAN-PRIORITAS-RANCANGAN.md`
- `goshell-linux/docs/SARAN-PRIORITAS-RANCANGAN.md`

Status: **usulan**. Belum ada perubahan perilaku aplikasi. Diskusikan dulu dengan pemilik proyek sebelum mengeksekusi.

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
2. **Data vault bisa hilang diam-diam.** Uji kompatibilitas ([UJI-KOMPAT-VAULT.md](UJI-KOMPAT-VAULT.md) di repo Windows) menemukan dua masalah:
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

## 4. Tindakan khusus Windows

Windows adalah **acuan** format vault dan calon rumah core bersama (`main`/`core/`).

| # | Tindakan | Prioritas | Catatan |
|---|---|---|---|
| W1 | ✅ 2026-12-10 (`5a500a9`, `23360df`) — uji kompatibilitas vault: `core/tests/compat_vault.rs`, `core/tests/compat/`, `core/tests/fixtures/vault_kompat/`, `scripts/uji-kompat-vault.ps1`, [UJI-KOMPAT-VAULT.md](UJI-KOMPAT-VAULT.md) | P3 | Fixture memakai rahasia palsu |
| W2 | ✅ 2026-12-10 — aturan schema (§3.1) ditulis di doc `VAULT_SCHEMA` (`core/src/model.rs`) dan `CLAUDE.md` | P2 | Tes `fixture_mencakup_semua_field_vault` sudah menjaga cakupan fixture |
| W3 | ✅ 2026-12-10 — `merge_data`: penyalinan `audit_key` dihitung sebagai `local_changed`; tes karakterisasi diganti `audit_key_dari_remote_langsung_disimpan` + `audit_key_lokal_bertahan` | P2 | Disamakan dengan Linux; Android menyusul (A3) |
| W4 | ✅ 2026-12-10 — pola `staged` (memori & kunci aktif tidak berubah bila tulis gagal) di `mutate`, `merge_data` (+ fungsi bebas `merge_into`), `adopt_remote` (`persist_with`), `upsert_host`, `delete_host`, `rename_key`, `delete_key`, `set_account_email`, `push_key`, `audit_key`; tes `tulis_gagal_memori_tidak_berubah` | P2 | Disamakan dengan `goshell-linux/crates/goshell-core/src/vault.rs`; Android belum |
| W5 | 🟡 Fase A ✅ di Windows core 1.2.0 (2026-12-10): `VAULT_SCHEMA = 4`, titik tulis memakai `SCHEMA_KNOWN_HOSTS`/`SCHEMA_TEAM` (= 3). Fase A juga ✅ di Linux 0.8.4 dan Android (`1e8beb4`). **Fase B ✅ di core Windows (2026-12-11, belum dirilis):** `SCHEMA_DB_META` (`set_db_meta`) dan `SCHEMA_TEAM_SYNC` (`pending_removals`, `missing_share_syncs`, `api_shared_at`) = 4; tes `fase_b_*` + `fase_b_hanya_set_db_meta_menulis_schema_4`. Android & Linux menyusul (langkah sama) | P2 | Fase B setelah Android 1.1.2 tersebar. Titik tulis lama (`push_known_host`, `ensure_identity`) memakai `max(VAULT_SCHEMA)` — di fase A ubah ke tingkat fiturnya (2/3) agar tidak ikut menulis 4 |
| W6 | `.gitlab-ci.yml`: `core:test`, `core:kompat`, `windows:test` (manual bila tidak ada runner Windows) | P5 | Hapus atau biarkan `.github/workflows/release.yml` sebagai arsip, dan catat keputusannya |
| W7 | Jalur Store ✅ 0.9.0: `Core/StoreUpdate.cs` (`StoreContext`, banner, pasang saat ditutup). Sisa: Authenticode untuk installer dan `GoShell.exe` + manifest bertanda tangan + `verify_release_signature` untuk installer | P6 | Rilis Store berikutnya harus menyertakan `StoreContext` |
| W8 | Pecah berkas besar saat menyentuhnya, bukan sebagai proyek tersendiri | perapian | `Views/ApiClientPage.cs` (2.524 baris), `Core/AppModel.cs` (1.766), `Views/DatabasePage.cs` (1.563), `Core/DbWorkspace.cs` (1.369), `Core/ApiClientModel.cs` (1.316) |
| W9 | Sisa Agen AI dari `STATUS.md`: uji SSH sungguhan, uji paket MSIX (folder kerja agen di AppData tervirtualisasi), larangan ssh lokal Codex/Antigravity, perintah multi-baris + stdin | P7 | Batasan ConPTY (repaint setelah resize) sudah dicatat di `RENCANA-AGEN-AI.md` §0.4 |
| W10 | Saat core disatukan (F1–F2), ambil modul Linux `telnet`, `recording`, `sftp_resume`, `sftp_tree` dan bandingkan `drive.rs` dengan `sync.rs` | P4 | — |

**Status tes saat evaluasi:** core 61/61, C# 89/89, Node 12/12. Push dan tag `v0.8.6` sudah ada di GitLab.
