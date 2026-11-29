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
