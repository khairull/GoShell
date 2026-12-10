# Usulan L5: modul khusus Linux dan core bersama

Tanggal: 2026-12-11. Status: **usulan, belum ada kode yang dipindahkan.** Rujukan: `SARAN-PRIORITAS-RANCANGAN.md` §3.2
(satu core bersama) dan tabel §4 baris L5.

Dokumen ini membandingkan enam modul yang hanya ada di core Linux (`crates/goshell-core/src/`) dengan padanannya di
Windows (`goshell/core` + aplikasi C#) dan Android (`goshell-android/core` + aplikasi Kotlin). Untuk tiap modul diberikan
rekomendasi: dipindah ke core bersama, ditunda, atau tetap khusus Linux.

## 1. Ringkasan

| Modul | Baris | Padanan Windows | Padanan Android | Rekomendasi |
|---|---|---|---|---|
| `telnet.rs` | 328 | `Terminal/StreamBackends.cs` (`TelnetBackend`, C#) | tidak ada | **Pindah** (fase F2), tanpa ekspor UniFFI dulu |
| `recording.rs` | 303 | `Terminal/SessionRecorder.cs` (format `.gslog`, C#) | tidak ada | **Tunda.** Format berbeda; pilih satu format dulu |
| `sftp_tree.rs` | 366 | `Core/SftpModel.cs` (folder lewat folder sementara, C#) | tidak ada | **Pindah setelah `sftp.rs` disamakan** |
| `sftp_resume.rs` | 648 | tidak ada (transfer tidak bisa dilanjutkan) | tidak ada | **Pindah setelah `sftp.rs` disamakan** |
| `drive.rs` | 457 | bagian dari `sync.rs` (satu berkas `vault.goshell`) | sama dengan Windows | **Perbaiki dulu** (§3): tata letak Drive tidak kompatibel |
| `forwarding_client.rs` | 231 | ditangani `ssh.exe` (OpenSSH) + `Terminal/X11.cs` | tidak relevan (tanpa X11/agent sistem) | **Tetap khusus Linux** (`cfg(unix)`) |

## 2. Prinsip pemindahan

1. **Format dan perilaku yang tersinkron disamakan dulu**, baru kode dipindah. Modul yang hanya dipakai lokal (Telnet,
   SFTP) aman dipindah lebih awal.
2. **Tanpa ekspor UniFFI pada langkah pertama.** Linux memakai core langsung dari Rust; Windows dan Android memakai
   UniFFI. Modul baru masuk core bersama sebagai Rust biasa di balik fitur Cargo (mis. `features = ["desktop-rust"]`),
   sehingga binding C#/Kotlin tidak berubah. Ekspor UniFFI ditambahkan hanya bila Windows/Android memutuskan
   memakainya.
3. **`api_store.rs` tetap identik byte-per-byte** (`ARSITEKTUR-LINUX.md` §5) dan menjadi contoh berkas yang sudah
   bersama.
4. Setiap pemindahan wajib membawa tesnya, dan `cargo test` core bersama dijalankan di ketiga platform (CI §3.3).

## 3. Temuan penting: Google Drive Linux tidak kompatibel dengan Windows/Android

> **Status 2026-12-11: langkah 1 sudah dikerjakan** di core Linux (`drive.rs`, `sync.rs`, lihat `CHANGELOG.md`). Langkah 2
> masih usulan.

Format vault di dalam berkas sama di ketiga core, tetapi **cara menyimpannya di Drive berbeda**:

- **Windows dan Android** (`sync.rs`): satu berkas bernama `vault.goshell` di `appDataFolder`. Dicari berdasarkan nama,
  diunduh, lalu ditimpa dengan `PATCH` pada ID yang sama.
- **Linux** (`drive.rs`): setiap unggahan membuat snapshot baru `goshell-vault-<uuid>.goshell` dengan daftar induk di
  `description` (`{"goshell":1,"parents":[...]}`). Yang diunduh adalah semua *head* (snapshot tanpa turunan), lalu
  digabung. `vault.goshell` dibaca sebagai snapshot akar tanpa induk.

Akibatnya bila satu akun Google dipakai Linux dan Windows/Android bersamaan:

1. **Perubahan dari Linux tidak pernah sampai ke Windows/Android.** Mereka hanya mencari `vault.goshell`, sedangkan
   Linux menulis `goshell-vault-*.goshell`.
2. **Perubahan Windows/Android setelah unggahan Linux pertama diabaikan Linux.** Snapshot Linux mencatat ID
   `vault.goshell` sebagai induk. Windows menimpa isi berkas itu tanpa mengubah ID-nya, jadi bagi Linux berkas itu tetap
   "leluhur", bukan head, dan tidak diunduh lagi.
3. **"Bersihkan riwayat" di Linux (`prune`) bisa menghapus `vault.goshell`** karena dianggap bukan head. Windows/Android
   lalu menganggap belum ada salinan dan membuat `vault.goshell` baru.

Nextcloud/GoCloud tidak terdampak: ketiga core memakai satu berkas dengan `If-Match` ETag yang sama.

Data tidak rusak (vault tetap terenkripsi dan setiap merge memakai aturan yang sama), tetapi sinkronisasi Drive lintas
platform **diam-diam tidak berjalan**. Ini perlu diperbaiki sebelum `drive.rs` dipertimbangkan masuk core bersama.

**Usulan perbaikan dua langkah:**

- **Langkah 1 (Linux saja, segera):** Linux tetap menulis snapshot, tetapi juga:
  - selalu memperlakukan `vault.goshell` sebagai head (isinya bisa berubah walau ID-nya tetap), sehingga selalu diunduh
    dan digabung;
  - setelah unggahan berhasil, menimpa `vault.goshell` dengan hasil gabungan, sehingga Windows/Android melihatnya;
  - `prune` tidak pernah menghapus `vault.goshell`.
  Dengan ini Linux kompatibel tanpa mengubah Windows/Android.
- **Langkah 2 (ketiga platform, opsional):** Windows/Android juga membaca head snapshot sebelum menimpa
  `vault.goshell`, sehingga unggahan bersamaan dari dua perangkat tidak saling menimpa. Baru setelah ini `drive.rs`
  layak menjadi kode bersama.

## 4. Rincian per modul

### 4.1 `telnet.rs`
- Isi: codec RFC 854 (`Codec`: negosiasi bertahap dan dibatasi, NAWS, TTYPE) dan `TelnetSession` (tokio).
- Windows punya klien setara di C# (`TelnetBackend`: ECHO/SGA/NAWS/TTYPE). Android tidak punya Telnet.
- Tidak ada data tersinkron, jadi aman dipindah. Ketergantungan hanya `crate::validate`.
- Manfaat: Android bisa mendapat Telnet dengan ekspor UniFFI kecil, dan Windows bisa mengganti parser C# dengan codec
  yang sudah dites.

### 4.2 `recording.rs`
- Linux: berkas `.gsr` (`GSR\x01`), bingkai bertanda waktu (output, resize, akhir) untuk diputar ulang, dienkripsi
  dengan kunci dari `Vault::recording_key`.
- Windows: berkas `.gslog` (`GSLG`), potongan AES-256-GCM berisi teks bersih atau mentah untuk dibaca seperti log, tanpa
  waktu putar ulang, dengan rotasi berkas `-partN`.
- Keduanya lokal (tidak disinkron) dan memakai kunci rekaman yang sama dari vault, jadi tidak ada masalah kompatibilitas
  saat ini. Namun memindahkan salah satunya ke core bersama berarti memilih satu format.
- Rekomendasi: tunda. Bila suatu saat rekaman perlu dibuka lintas platform, rancang format bersama yang menggabungkan
  keduanya (bingkai bertanda waktu ala `.gsr` + rotasi ala `.gslog`), dengan pembaca untuk kedua format lama.

### 4.3 `sftp_tree.rs` dan `sftp_resume.rs`
- Keduanya submodul `sftp.rs` Linux (`#[path]`) dan menambah metode ke `SftpClient`:
  - `sftp_tree`: unggah/unduh folder ke folder sementara lalu dipublikasikan utuh, tidak digabung ke folder yang ada.
  - `sftp_resume`: rencana transfer yang bisa disimpan (hanya path dan identitas berkas). Isi sebagian divalidasi ulang
    dengan SHA-256 sebelum dilanjutkan.
- `sftp.rs` Linux (665 baris) jauh berbeda dari Windows (356 baris), jadi kedua modul ini baru bisa dipindah setelah
  `SftpClient` disamakan.
- Urutan: samakan `sftp.rs` → pindahkan `sftp_tree` → pindahkan `sftp_resume`. Windows/Android memakainya hanya bila
  memutuskan memakai transfer dari core.

### 4.4 `forwarding_client.rs`
- Isi: penerusan SSH agent lewat `SSH_AUTH_SOCK` dan X11 ke display lokal, opt-in per sesi, tanpa pernah membuka
  endpoint lokal pilihan server. Dipakai `ssh.rs` dan `shell.rs` Linux.
- Windows menyerahkan ini ke `ssh.exe` (OpenSSH) dan `X11.cs`; Android tidak punya agent sistem atau X11.
- Rekomendasi: tetap khusus Linux. Bila core bersama dipakai Linux lewat path dependency (F3), modul ini cukup di balik
  `cfg(unix)`.

## 5. Urutan yang diusulkan

1. **Perbaikan Drive langkah 1** (§3) di Linux. Ini perbaikan bug sinkronisasi, bukan penyatuan core, dan perlu
   persetujuan tersendiri.
2. F1/F2 dari §3.2: samakan `sftp.rs`, lalu pindahkan `telnet.rs` ke core bersama di balik fitur Cargo, tanpa UniFFI.
3. Pindahkan `sftp_tree.rs`, lalu `sftp_resume.rs`.
4. Putuskan format rekaman bersama (opsional).
5. F3: aplikasi Linux pindah ke `main/apps/linux` dan memakai core bersama lewat path dependency.
   `forwarding_client.rs` ikut sebagai modul `cfg(unix)`.

Setiap langkah yang menyentuh core Windows atau Android dikerjakan di repo masing-masing dengan persetujuan pemiliknya.
Repo Linux hanya menyiapkan modul dan tesnya.
