# Saran untuk GoShell Android (dari pengerjaan versi Windows)

Ditulis 28 November 2026 setelah evaluasi dan perbaikan versi Windows (branch `windows`, rilis 0.7.6–0.7.7).
Dokumen ini untuk dibaca pengembang Android (Antigravity). Setiap saran menyebut lokasi kode Android yang terkait dan
rujukan implementasi di branch `windows` yang sudah diuji. Bahasa: diskusikan dulu dengan pemilik proyek sebelum
mengubah perilaku fitur.

Urutan menurut prioritas: **P1 = celah keamanan, kerjakan dulu**, P2 = penting, P3 = perapian.

---

## P1. Auto-isi password `sudo` mengirim password ke prompt palsu

**Lokasi:** `apps/android/app/src/main/java/id/my/elkhair/goshell/terminal/SshTermSession.kt`
(`inspectForSudo`, sekitar baris 213–236; `SUDO_PROMPT_REGEX` baris ~314).

**Masalah saat ini:**
- Password host dikirim otomatis setiap kali **output server** cocok dengan `SUDO_PROMPT_REGEX`, tanpa melihat apakah
  pengguna benar-benar menjalankan `sudo`.
- `tail` di-`trimEnd()`, jadi teks prompt yang sudah diikuti baris baru (artinya bukan prompt yang sedang menunggu) tetap
  cocok. Regex `sudo.*password.*:` juga sangat longgar.
- Akibatnya password host bisa terkirim ke:
  1. **Teks prompt palsu di output** — mis. `cat` file atau `tail -f` log yang berisi `[sudo] password for admin:`.
     Password lalu terketik ke shell, terlihat di layar, dan masuk riwayat bash.
  2. **Server lain lewat ssh bersarang** — pengguna ssh dari server A ke server B; server B (yang tidak tepercaya)
     menampilkan prompt sudo palsu → password server A terkirim ke server B.
  3. Program apa pun yang mencetak teks mirip prompt.

**Perbaikan yang disarankan** (sama dengan aturan `SudoGuard` di Windows, sudah diuji 22 skenario):
1. **Siaga hanya dari perintah yang dijalankan pengguna.** Lacak input pengguna (ketikan, tempel, snippet, broadcast)
   sampai Enter; siaga 15 detik hanya bila baris yang dieksekusi berisi `sudo` sebagai perintah
   (`(?:^|[;&|]\s*)sudo\b`). Untuk perintah dari riwayat (panah atas), ambil baris layar dari emulator saat Enter.
   Abaikan urutan escape (`ESC [ ... huruf`) saat melacak ketikan. Ctrl+C / Ctrl+U membatalkan siaga.
   **Teks "sudo" di output server tidak boleh memicu siaga.**
2. **Prompt harus teks terakhir di layar.** Ambil segmen setelah `\n` terakhir (jangan `trimEnd` sampai menghapus baris
   baru). Teks prompt yang sudah diikuti baris baru adalah teks biasa.
3. **Sebelum prompt hanya boleh ada gema perintah itu sendiri** (atau potongan akhirnya bila gema terlambat). Bila ada
   baris lain di antara Enter dan prompt → batal.
4. **Prompt harus menyebut username host ini:** `^\[sudo\]\s*(password|kata sandi)\s+(for|untuk)\s+(?<u>\S+)\s*:$`.
   Username lain → jangan isi (beri tahu pengguna). `Password:` polos → **minta konfirmasi**, jangan isi diam-diam
   (bisa milik program lain, mis. `sudo ssh ...`).
5. **Pelajari prompt asli server** (`user@host` pada Enter pertama yang memuat username host). Isi diam-diam hanya bila
   perintah dijalankan dari prompt itu; selain itu minta konfirmasi.
6. **Setelah pengguna menjalankan `ssh`/`telnet`/`mosh` dari sesi itu**, semua pengisian berikutnya di sesi tersebut
   wajib konfirmasi sampai reconnect (prompt asli bisa dipalsukan server lain).
7. **Tepat sebelum mengirim password, cek lagi** bahwa teks terakhir di layar masih prompt sudo (setelah jeda
   ±150 ms). Bila sudah tidak, jangan kirim.
8. **Konfirmasi punya batas waktu** (Windows: 60 detik). Konfirmasi yang kedaluwarsa tidak mengirim apa pun. Bila
   pengguna mengetik sendiri lalu Enter, konfirmasi batal.
9. **Berhenti bila sudo menolak** (`Sorry, try again`, `incorrect password`, `Maaf, coba lagi`, `authentication
   failure`) agar tidak memicu lockout PAM. Isi maksimal sekali per perintah.
10. **Catat di audit** setiap pengisian (`sudo.autofill`, user@host, "otomatis"/"konfirmasi"), tanpa password.
11. Broadcast: password tetap dikirim lewat `writeDirect` per sesi (sudah benar), tidak pernah lewat `onBroadcastWrite`.
    Setiap sesi melacak siaganya sendiri dari input broadcast yang ia terima.

**Rujukan Windows (branch `windows`):**
- `apps/windows/GoShell/Terminal/SudoGuard.cs` — logika murni, mudah diterjemahkan ke Kotlin.
- `apps/windows/GoShell.Tests/SudoGuardTests.cs` — 22 skenario uji; sebaiknya dijadikan unit test JVM di Android.
- Pemakaian: `TerminalSession.cs` (`MaybeAutoFillSudoPassword`, `FillSudoPassword`, `ConfirmSudoFill`).

---

## P1. Data team bisa menimpa data pribadi & membuka agent forwarding/X11

**Lokasi:** `core/src/team.rs` di branch `android`, fungsi `apply_master_bundle` (sekitar baris 1173).

Core Android punya `team.rs` sendiri yang belum memuat dua pengaman yang sudah ada di branch `windows`
(commit `ad4ea6d`):
1. **Record pribadi ber-ID sama tidak boleh tertimpa data team.** Tambahkan helper
   `owned_by_team(local_team, local_proposed, team_id)` dan, untuk host/key/snippet/forward/database, lewati item
   bundle bila sudah ada record lokal ber-ID sama yang bukan milik team itu. Catat ke audit
   `team.skip_conflict` ("N item team dilewati: ID sama dengan data pribadi").
2. **Agent forwarding & X11 selalu mati untuk host team:** `h.agent_forwarding = false; h.x11_forwarding = false;`
   sebelum disimpan. Keputusan pemilik proyek: **forwarding & X11 tidak untuk host team**, termasuk di perangkat Master.
   Di Android, pastikan juga UI editor host mengunci kedua opsi untuk host team (bila opsinya ada).
3. Tambahkan unit test `data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11` (salin dari branch `windows`).

Jangka panjang: **satukan core** `windows` dan `android` (terutama `team.rs` dan `sync.rs`) supaya perbaikan keamanan
tidak perlu ditulis dua kali.

---

## P2. Login Google: project & status OAuth

- Client OAuth resmi GoShell ada di project Google **625349121618** ("goshell", sama dengan `google-services.json`).
  Jangan memakai client dari project `1070260562145` (goshell-515501): statusnya masih *Testing* dan login diblokir
  dengan "Error 403: access_denied".
- Sebelum rilis publik, layar persetujuan OAuth harus berstatus **In production**; bila masih *Testing*, hanya akun
  test user yang bisa login.
- Izin yang diminta cukup `openid email profile` + `drive.appdata`. Halaman kebijakan privasi sudah memuat pernyataan
  **Limited Use** Google API.

## P2. Kebijakan privasi & listing toko

- Halaman https://elkhair.my.id/kebijakan-privasi akan diperbarui agar mencakup Android dan Windows; bahan teksnya ada di
  branch `windows`: `docs/KEBIJAKAN-PRIVASI-WINDOWS.md`. Pastikan `docs/PRIVASI-ANDROID.md` dan formulir **Data safety**
  Google Play konsisten dengan halaman itu (tanpa telemetri, data terenkripsi di perangkat, sync opsional).
- Versi Windows sudah diajukan ke Microsoft Store sebagai **GoShell SSH Client** (nama "GoShell" sudah dipakai pihak
  lain di Store). Periksa juga ketersediaan nama di Google Play.

## P3. Test integrasi Nextcloud kadang gagal

`core/tests/sync_nextcloud.rs` (dan `team_nextcloud.rs` bila ada) menunggu mock Nextcloud hanya 50×100 ms tanpa
memastikan siap. Saat seluruh suite berjalan, Python bisa butuh lebih dari 5 detik → test gagal acak. Perbaikan di
branch `windows`: tunggu hingga 300×100 ms (30 detik) lalu `assert!(ready, "mock Nextcloud tidak siap ...")`.

## P3. Lain-lain

- Samakan versi crate `core/Cargo.toml` dengan versi aplikasi agar mudah dilacak.
- Simpan logika deteksi yang sensitif (seperti auto-sudo) di kelas tanpa ketergantungan UI agar bisa diuji unit.

---

## Status Tindak Lanjut di Android (v1.1.1 — 29 November 2026, commit `ca85a9c`)

| Prioritas | Item | Status | Keterangan |
|---|---|---|---|
| **P1** | Pengaman auto-isi password `sudo` (`SudoGuard`) | ✅ Selesai | Diport penuh ke `SudoGuard.kt`, terintegrasi di `SshTermSession.kt` (cek ulang 150 ms, konfirmasi 60 dtk, audit `sudo.autofill`), **22/22 unit test lulus** (`SudoGuardTest.kt`) |
| **P1** | Proteksi data Team (`owned_by_team` + matikan agent/X11 forwarding) | ✅ Selesai | Disinkronkan dari `team.rs` Windows v0.7.7 (termasuk peran `Admin` & nama lengkap/email), unit test `data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11` lulus |
| **P2** | OAuth Google (project `625349121618`, status *In production*) | ✅ Selesai | Seluruh SHA-1 Play (klasik, post-quantum, kunci sebelumnya) & rilis sudah terdaftar; project lama `goshell-515501` sudah *shut down* |
| **P2** | Kebijakan privasi & pernyataan Limited Use | ✅ Selesai | `docs/PRIVASI-ANDROID.md` diperbarui mencakup v1.1.1 & pernyataan **Google API Limited Use** |
| **P3** | Timeout mock Nextcloud di `core/tests/sync_nextcloud.rs` | ✅ Selesai | Dinaikkan ke 30 detik (`300 × 100 ms`) + `assert!` |
| **P3** | Versi crate `core/Cargo.toml` & pemisahan kelas non-UI | ✅ Selesai | `goshell-core` dinaikkan ke `1.1.1`; `SudoGuard.kt` murni non-UI |

---

# Pembaruan 1 Desember 2026 — perubahan Windows 0.7.8 s.d. 0.8.2 yang perlu diikuti Android

Rujukan: branch `windows`, tag `v0.8.2` (commit `8bfdff4`). Core Android saat ini setara Windows **0.7.7** untuk Team
(`team.rs`) dan belum punya perubahan di bawah. Karena Windows dan Android bisa berada di **Team dan vault yang sama**,
butir P1 menyangkut **kompatibilitas data antar-platform**, bukan sekadar fitur.

## P1. Sync Team dua arah — item baru Admin/Ketua bisa terhapus

**Gejala (ditemukan di Windows):** Admin menambah snippet/host ke team → muncul pesan sinkron → item hilang dan tidak
pernah sampai ke team. Juga sebaliknya: kiriman Admin yang lama menghapus item baru milik Ketua.

**Penyebab:** `apply_master_bundle` (`core/src/team.rs`) menganggap paket dari pihak lain berisi data team **lengkap**,
sehingga item team lokal yang tidak ada di paket ditandai terhapus. Untuk Admin (menarik data Ketua) dan Ketua (menerima
pembaruan Admin) ini salah karena keduanya sama-sama menulis.

**Perbaikan di Windows (port ke Android):**
- `apply_master_bundle(d, team_id, bundle, merge: bool)`. `merge = true` untuk Admin yang menarik data Ketua
  (`team.role == Admin` di `sync_as_member`) dan Ketua yang menerima `admin_updates`; `false` untuk anggota biasa & join.
- `local_is_newer`: versi lokal yang `updated_at`-nya lebih baru tidak ditimpa (termasuk tombstone).
- `keep_absent`: item lokal yang tidak ada di paket hanya dihapus bila lebih lama dari `bundle.updated_at`
  (toleransi jam `MERGE_SKEW_MS` = 5 menit).
- Koleksi API bersama: `TeamMembership.api_shared_at` — Ketua hanya menerima `api_shared_json` dari paket Admin yang
  lebih baru.
- Unit test: `gabung_dua_arah_tidak_menghapus_item_baru_yang_belum_ada_di_paket`,
  `gabung_dua_arah_versi_lokal_lebih_baru_dipertahankan`.

**Selama Android belum diperbarui:** Admin di Android tetap bisa kehilangan item baru; Ketua di Android bisa kehilangan
item karena kiriman Admin lama. Sarankan pengguna memakai Windows ≥ 0.7.9 untuk peran Ketua/Admin.

## P1. Pencabutan akses Team (Admin mengeluarkan anggota, team dibubarkan)

**Masalah lama:** Admin yang mengeluarkan anggota tidak bisa mencabut share / merotasi kunci (hanya Ketua yang memegang
folder & kunci tanda tangan), dan anggota yang dikeluarkan atau team yang dibubarkan **tetap menyimpan salinan aset team
(termasuk password)** di perangkat anggota/Admin.

**Perbaikan di Windows:**
- `TeamBundle.remove_requests` + `TeamMembership.pending_removals`: Admin mengeluarkan anggota biasa → diminta ke Ketua;
  Ketua mengeksekusi di `sync_as_master` lewat `remove_member_as_master` (cabut share, hapus berkas kunci/undangan,
  rotasi epoch, enkripsi ulang `data.goshell`). Di sisi Admin anggota itu langsung disembunyikan.
- `TeamMembership.missing_share_syncs` + `REVOKE_AFTER_MISSING = 3`: bila share folder team hilang 3 sync berturut-turut
  (dibubarkan/dikeluarkan) → `purge_team_local` menghapus item team (kredensial ikut terbuang), membatalkan usulan, dan
  menutup keanggotaan. `team_leave` juga memakai `purge_team_local`.
- **API berubah (UniFFI):**
  - `team_dissolve(team_id, account, delete_assets: bool) -> Vec<String>` — pilih "kembalikan aset ke pribadi" atau
    "hapus aset team"; hasilnya daftar kredensial yang pernah terbagi (perlu dirotasi).
  - `TeamSyncReport.revoked_teams: Vec<String>` — tampilkan pemberitahuan "akses ke team … dicabut".
  - `exposed_credentials` kini dihitung dari isi paket (ikut jump host & SSH key yang terbawa otomatis).
- Tes e2e `core/tests/team_nextcloud.rs` diperluas: Admin (member2) + member3, revoke, dan bubar. Mock Nextcloud
  (`scripts/test-nextcloud-mock.py`) ditambah user `member3`.

**Yang perlu di UI Android (`ui/TeamScreen.kt`):** dialog bubarkan dengan dua pilihan + daftar kredensial untuk
dirotasi; pesan Admin "dikeluarkan — menunggu Ketua merotasi kunci"; notifikasi `revokedTeams` setelah sync.

## P1. Field vault baru — jangan sampai terbuang saat Android menyimpan vault

Windows 0.8.0 menambah field di `VaultData` (`core/src/model.rs`), semuanya `#[serde(default)]`:
- `db_meta_json: Option<String>`, `db_meta_updated_at: i64` — metadata diagram database (posisi, warna, grup,
  keterangan tabel/kolom), ikut sync dengan aturan "terbaru menang" di `merge_remote` (`vault.rs`).
- Field team baru di atas (`pending_removals`, `missing_share_syncs`, `api_shared_at`, `remove_requests`).

Core Android yang belum mengenal field ini **membuangnya** setiap kali menyimpan dan mengunggah vault. Datanya tidak
hilang permanen (Windows mengunggah ulang karena `db_meta_updated_at` lebih baru), tetapi terjadi unggah bolak-balik dan
metadata diagram bisa tertunda. Minimal: tambahkan field-field itu ke `VaultData` & `merge_remote` meski belum dipakai UI.

## P2. Fungsi core baru

| Fungsi | Kegunaan di Android |
|---|---|
| `Vault::verify_password(password) -> bool` | Konfirmasi aksi sensitif tanpa membuka ulang vault (waktu-konstan, gagal dicatat di audit) |
| `Vault::db_meta()` / `set_db_meta(json)` | Metadata diagram DB (format JSON di `apps/windows/GoShell/Core/DbMeta.cs`, kunci `"<idKoneksi>|<database>"`) |

## P2. Cek pembaruan paket server untuk semua distro (`core/src/server_info.rs`)

- Skrip baru `UPDATES_SCRIPT`: apt (umur & `-security`), dnf/yum (cache dulu, baris terpotong, `updateinfo`,
  `needs-restarting -r`), zypper (+ patch keamanan, `needs-rebooting`), pacman (`checkupdates`), apk, xbps, FreeBSD pkg;
  deteksi reboot dari modul kernel yang terhapus. Batas waktu `UPDATES_TIMEOUT_SECS = 170`.
- `ServerUpdateInfo` bertambah `cache_age_secs: Option<u64>`, `stale: bool`, `error: String` → `ui/ServerInfoScreen.kt`
  bisa menampilkan "Data lama", "Cek gagal", "Tidak didukung". AlmaLinux/RHEL sebelumnya selalu kosong.

## P2. Nama penyedia sync: "GoCloud/Nextcloud"

Untuk publik, semua teks UI yang menyebut **GoCloud** di Windows kini **GoCloud/Nextcloud** (README & kebijakan
privasi juga). Android masih punya ±34 kemunculan "GoCloud" di `apps/android/.../goshell`. Catatan: identitas penyedia di
error core (`CloudAuth { provider: "GoCloud" }`) **sengaja tidak diubah**; Windows memetakan ke nama tampilan
(`SyncStore.Display`). Jangan ubah string identitas itu di core.

## P3. Fitur Windows yang bisa disamakan (opsional, diskusikan dengan pemilik proyek)

- **Lihat kata sandi dengan verifikasi** (`apps/windows/GoShell/Core/RevealGuard.cs`): kolom password Android saat ini
  selalu tersamar tanpa tombol lihat (`ui/Common.kt`). Bila ingin ditambah: ikon mata → `BiometricPrompt`
  (`BIOMETRIC_STRONG or DEVICE_CREDENTIAL`) atau master password via `verify_password`; izin berlaku N detik
  (pengaturan 15 dtk–15 mnt, bawaan 1 menit) lalu semua kolom disembunyikan; dicabut saat vault dikunci; 5× salah =
  jeda 30 dtk; audit `secret.reveal`. Password yang baru diketik pengguna boleh dilihat tanpa verifikasi.
- **Sorot Otomatis terminal** (`Assets/terminal/highlight.js`, tes `GoShell.Tests/highlight.test.js` 12 kasus):
  Android memakai renderer native (`termview/`), jadi logikanya perlu diport ke Kotlin di jalur data sebelum emulator.
  Aturan penting: hanya teks dengan warna bawaan; lewati isi CSI/OSC/DCS/APC walau terpotong antar-potongan; mati di
  layar alternatif (`?1049h/l`, `?1047`, `?47`); data asli untuk rekaman & auto-sudo tidak diubah.
- **Tema terminal** baru (`Terminal/TerminalThemes.cs`): Neon, Kontras Tinggi, Hacker — palet ANSI 16 warna bisa
  disalin ke `terminal/TerminalThemes.kt`. Font JetBrains Mono & Nerd Font (SIL OFL) ada di `Assets/terminal/fonts`.
- **Database**: diagram tersimpan, ekspor Kamus Data/DBML/DDL, snapshot & Schema Diff — logika murni di
  `Core/SchemaModel.cs` (tanpa UI) bila Android ingin fitur serupa.
- **Kamus CLI**: shortcut kustom dengan notasi teks → urutan byte terminal (`KeySequence` di `Core/CliDictionary.cs`).

## P2. Kartu gabungan untuk salinan identik (Windows 0.8.3)

Item yang dibagikan ke beberapa team disimpan sebagai **salinan per team** (tiap salinan terenkripsi dengan kunci team
masing-masing). Akibatnya pengguna yang ada di beberapa team — atau punya salinan pribadi — melihat item yang sama
berkali-kali. Windows 0.8.3 menggabungkannya **hanya di tampilan** (format data & enkripsi tidak berubah):
- Kunci isi per jenis (`apps/windows/GoShell/Core/AppModel.Copies.cs`): host (label, alamat, port, user, metode login,
  hash password, sidik jari key — bukan ID, jump host, proxy, env, charset), snippet (label, perintah), key (label,
  sidik jari, ada private key, hash passphrase), forward, DB (termasuk hash password/CA). Isi berbeda → kartu terpisah.
- Salinan utama: pribadi → team yang dikelola (Ketua/Admin) → team sebagai anggota; lencana semua sumber di kartu.
- Edit kartu gabungan memperbarui semua salinan yang boleh ditulis (salinan team-anggota tidak disentuh); centang team
  di editor = team tempat salinan ada; hapus centang = salinan team itu dicabut; semua dicabut → jadi pribadi.
  Algoritma murni `CopyGroups.Reconcile` + tes `GoShell.Tests/CopyTests.cs` (9 kasus).
- Hapus kartu gabungan menghapus salinan yang boleh ditulis dan menyebut sumbernya di konfirmasi.

Android sebaiknya menerapkan aturan yang sama agar tampilan konsisten.

## Saran jangka panjang

Core `windows` dan `android` sudah berbeda di 22 berkas (±1.200 baris). Disarankan **menyatukan core** (minimal
`team.rs`, `sync.rs`, `model.rs`, `vault.rs`, `server_info.rs`) ke satu sumber, lalu masing-masing aplikasi hanya
membuat ulang binding UniFFI. Perubahan yang mengubah signature UniFFI di atas (`team_dissolve`, `TeamSyncReport`)
perlu disesuaikan sekaligus di UI Android saat penyatuan.

## Status tindak lanjut Pembaruan 1 Desember (Android 1.1.2, 2026-12-11)

| Prioritas | Butir | Status | Catatan |
|---|---|---|---|
| **P1** | Sync Team dua arah | ✅ Selesai | `core/src/team.rs` setara branch `windows` sebelum schema 4 fase A (`419d0be^`, Windows 0.8.7); unit test `gabung_dua_arah_*` lulus |
| **P1** | Pencabutan akses Team & API `team_dissolve`/`revoked_teams` | ✅ Selesai | e2e `core/tests/team_nextcloud.rs` + mock `member3` lulus; UI di `TeamScreen.kt` |
| **P1** | Field vault baru (`db_meta_*`, field Team) | ✅ Selesai | `model.rs` setara Windows; tes `db_meta_ikut_sync_terbaru_menang` |
| **P2** | `verify_password`, `db_meta()`/`set_db_meta()` | ✅ Selesai | `verify_password` dipakai RevealGuard; `db_meta` belum dipakai UI Android |
| **P2** | Cek pembaruan paket semua distro | ✅ Selesai | `server_info.rs` + `ServerInfoScreen.kt` |
| **P2** | Teks "GoCloud/Nextcloud" | ✅ Selesai | Identitas penyedia di error core tidak diubah |
| **P3** | Lihat kata sandi dengan verifikasi, Kamus CLI | 🟡 Terkompilasi | `RevealGuard.kt`, `CliDictionary.kt`; unit test JVM, belum diuji di perangkat |
| **P3** | Sorot Otomatis terminal, tema baru, fitur DB lanjutan | ⬜ Belum | — |
| **P2** | Kartu gabungan salinan identik (Windows 0.8.3) | ⬜ Belum | — |
| — | Schema 4 fase A & sync Drive langkah 2 (snapshot Linux) | ✅ Selesai (belum dirilis) | Commit `1e8beb4`; uji lintas core 0 masalah |
| — | Pola *staged* `Vault::mutate` & normalisasi `api_store` | ⬜ Belum | Ada di core Windows/Linux; Android menyusul (branch `perbaikan/tulis-atomik-core` baru menangani berkas sementara unik) |
