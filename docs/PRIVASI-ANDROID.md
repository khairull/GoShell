# Kebijakan Privasi GoShell untuk Android

Berlaku untuk aplikasi **GoShell** (`id.my.elkhair.goshell`) versi **1.0.0 – 1.1.1** dan seterusnya. Melengkapi kebijakan umum di
[PRIVASI.md](PRIVASI.md). Pengembang: eLKhair dev · Kontak: ykhair765@gmail.com

## Ringkasan
- GoShell **tidak memiliki server sendiri**, **tidak menampilkan iklan**, dan **tidak mengirim analitik/telemetri**.
- Semua data Anda disimpan di perangkat dalam **vault terenkripsi** (Argon2id + XChaCha20-Poly1305, `VAULT_SCHEMA = 3`).
- Pengembang **tidak dapat membaca** data Anda, termasuk salinan vault yang disinkronkan atau data Team yang dibagikan lewat Nextcloud.

## Data yang disimpan di perangkat
| Data | Lokasi | Perlindungan |
|---|---|---|
| Host, password, SSH key, snippet, port forwarding, koneksi database, kunci server tepercaya (`known_hosts`), keanggotaan Team, koleksi/environment API Client | Folder privat aplikasi | Vault terenkripsi dengan master password Anda + cadangan rotasi terenkripsi `.bak1`–`.bak5` |
| Kunci vault untuk buka dengan sidik jari/biometrik | Folder privat aplikasi | Dibungkus kunci Android Keystore (hardware, StrongBox bila ada); hanya bisa dipakai setelah verifikasi biometrik |
| App password & profil (nama lengkap/email) Nextcloud/GoCloud | Folder privat aplikasi | Dienkripsi kunci Android Keystore |
| Audit log (kejadian keamanan, termasuk `sudo.autofill` tanpa password) | Folder privat aplikasi | Terenkripsi & berantai, **tidak** disinkronkan |
| Rekaman sesi (`.cast`) & ekspor hasil query (CSV/JSON) | Folder cache sementara | Hanya dibuat atas tindakan eksplisit pengguna untuk dibagikan lewat *share sheet* Android |
| Preferensi tampilan (keyboard, baris tombol, toggle auto-sudo) | Folder privat aplikasi | Tidak berisi rahasia |

- Master password **tidak pernah** disimpan atau dikirim.
- **Backup Android** (Google One) dan **transfer perangkat** dinonaktifkan untuk seluruh data aplikasi.
- **Screenshot dan rekam layar diblokir** (`FLAG_SECURE`) di semua layar GoShell rilis.
- Keyboard terminal bawaan GoShell bekerja di dalam aplikasi, sehingga ketikan perintah/password tidak melewati
  keyboard pihak ketiga. Saat memakai keyboard sistem, GoShell meminta keyboard tidak mempelajari ketikan.

## Data yang dikirim (hanya atas tindakan Anda)
| Tujuan | Data | Kapan |
|---|---|---|
| Server SSH/database yang Anda tambahkan | Kredensial login server tersebut, perintah yang Anda ketik, file yang Anda edit/unggah via SFTP | Saat Anda membuka terminal, SFTP, forwarding, info server, atau database |
| **Nextcloud / GoCloud** pilihan Anda | Salinan vault **terenkripsi** (`GoShell/vault.goshell`), bundle Team terenkripsi, serta permintaan profil akun (`displayname`/`email` via OCS API) | Bila sync Nextcloud/GoCloud atau fitur Team diaktifkan |
| **Google Drive** akun Anda | Salinan vault **terenkripsi** di folder data aplikasi (`appDataFolder`, tidak terlihat di Drive biasa) | Bila sync Google Drive diaktifkan |
| Google (otorisasi) | Identitas akun Google & izin akses `drive.appdata` lewat Google Identity Services | Saat Anda menghubungkan Google Drive |
| Endpoint API / Host di menu API Client & Alat | Permintaan HTTP/HTTPS (API Client), sambungan TCP/TLS, dan permintaan DNS | Saat Anda menjalankan API Client, cek status online host, atau alat jaringan |

**Kepatuhan Google API Limited Use:** Penggunaan dan transfer informasi yang diterima GoShell dari Google API mematuhi
*Google API Services User Data Policy*, termasuk persyaratan **Limited Use**. Izin yang diminta hanya `openid`, `email`,
`profile`, dan `drive.appdata` (khusus folder data aplikasi GoShell). GoShell **tidak dapat** membaca file Google Drive
Anda yang lain. Akses dapat dicabut kapan saja di https://myaccount.google.com/permissions.

**Nextcloud / GoCloud:** Alamat server diisi manual oleh pengguna (`https://`). GoShell memakai *app password* khusus
(Login Flow v2); password akun Anda tidak pernah dimasukkan ke aplikasi dan dapat dicabut kapan saja di Nextcloud →
Settings → Security, atau dengan tombol *Putuskan* di GoShell.

## Izin Android dan alasannya
| Izin | Alasan |
|---|---|
| Internet | Menghubungi server SSH/database, API Client, dan penyimpanan sync pilihan Anda |
| Biometrik | Membuka vault dengan sidik jari/wajah (opsional) |
| Layanan latar depan & notifikasi | Menjaga sesi SSH, transfer/editor SFTP, koneksi DB, dan port forwarding tetap tersambung saat aplikasi di latar; notifikasi tidak menampilkan nama/alamat server |
| Perangkat di sekitar / akses jaringan lokal (Android 16+) | Menjangkau server di jaringan lokal/kantor (mis. 10.x, 172.16.x, 192.168.x). **Tidak dipakai untuk lokasi** |

GoShell tidak meminta izin lokasi, kontak, kamera, mikrofon, atau penyimpanan. File dipilih sendiri oleh Anda
melalui pemilih file Android (SAF).

## Keamanan
- Kunci server baru harus Anda verifikasi (fingerprint SHA-256) sebelum tersambung; kunci yang berubah ditolak.
- **SudoGuard:** isi otomatis password `sudo` hanya aktif atas perintah `sudo` yang dieksekusi pengguna, memeriksa prompt asli server, menolak prompt palsu/user lain, meminta konfirmasi untuk sesi SSH bersarang, dan berhenti otomatis bila sudo menolak (anti-lockout PAM).
- **Perlindungan Data Team:** data Team tidak dapat menimpa record pribadi ber-ID sama, dan `agent_forwarding`/`x11_forwarding` selalu dimatikan untuk host Team.
- Koneksi database memvalidasi sertifikat TLS secara bawaan.
- Vault terkunci otomatis setelah 1 menit di latar (5 menit saat membuka dialog sistem) atau 5 menit tanpa sentuhan.
- Server tidak dapat menulis ke clipboard perangkat Anda (OSC 52 diabaikan).

## Retensi dan penghapusan
- Data di perangkat terhapus saat aplikasi di-uninstall atau datanya dibersihkan.
- Salinan vault di Nextcloud/GoCloud dan Google Drive tetap milik Anda; hapus file `GoShell/vault.goshell` di Nextcloud,
  atau hapus data aplikasi GoShell di Google Drive → Setelan → Kelola aplikasi.
- Karena pengembang tidak menyimpan data Anda, tidak ada data yang perlu dimintakan penghapusannya ke pengembang.

## Anak-anak
GoShell adalah alat administrasi server untuk pengguna dewasa/profesional dan tidak ditujukan untuk anak-anak.

## Perubahan kebijakan
Perubahan akan dicantumkan di halaman ini beserta tanggalnya. Terakhir diperbarui: **30 November 2026** (v1.1.1).

---

# Fitur GoShell untuk Android (Listing Play Store — v1.1.1)

**GoShell** — klien SSH aman untuk Android, satu vault dengan GoShell Desktop.

## Deskripsi singkat (Play Store, maks. 80 karakter)
Klien SSH aman: terminal, SFTP, database, Team & vault terenkripsi tersinkron.

## Deskripsi lengkap
GoShell adalah klien SSH untuk administrator server dan tim keamanan (CSIRT) dengan fokus keamanan.
Semua host, password, SSH key, koneksi database, dan koleksi API tersimpan dalam vault terenkripsi dan bisa
disinkronkan dengan GoShell Desktop lewat Nextcloud/GoCloud atau Google Drive Anda sendiri — tanpa server pihak ketiga.

**Terminal "rasa Linux"**
• Emulasi xterm-256color: vim, htop, tmux, mc tampil benar + 7 tema warna terminal
• Keyboard terminal GoShell (Ctrl, Alt, Esc, Tab, panah, simbol) — ketikan tidak melewati keyboard pihak ketiga
• Pengaman isi otomatis password sudo (SudoGuard), broadcast multi-tab, rekaman sesi (.cast)
• Dukungan keyboard fisik & pintasan (Ctrl+Tab, Ctrl+B, Ctrl+Shift+V), Samsung DeX & tablet lanskap
• Layar split tablet yang dapat digeser dengan mode bilah ikon host yang ringkas
• Jump host dan proxy SOCKS5/HTTP

**Keamanan**
• Vault Argon2id + XChaCha20-Poly1305 (skema v3) + cadangan vault otomatis, buka dengan biometrik (Android Keystore)
• Verifikasi fingerprint server; kunci server tepercaya ikut tersinkron antarperangkat
• Kunci otomatis, screenshot diblokir, tanpa backup cloud Android, tanpa iklan & telemetri
• Audit log terenkripsi berantai dengan ekspor CSV

**Sinkronisasi & Kolaborasi Team**
• Nextcloud / GoCloud (Login Flow v2, alamat server manual, tampil nama lengkap/email)
• Google Drive (folder data aplikasi, akses minimal `drive.appdata`)
• Manajemen Team terenkripsi via Nextcloud (Ketua/Admin/Anggota, review usulan, proteksi data pribadi)

**Alat kerja**
• SFTP 2 panel di tablet + Editor Teks SFTP dengan auto-upload, unggah/unduh, folder, ganti nama, hapus
• Port forwarding lokal (-L), remote (-R), dan SOCKS (-D)
• Info server live (CPU, memori, disk, load) + cek pembaruan paket server Linux
• Klien database (PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse) + ekspor CSV/JSON
• API Client ringan (tersinkron dengan koleksi & environment GoShell Desktop)
• Status online host (ping TCP + ms), DNS, dan cek sertifikat TLS

## Jawaban "Keamanan data" Play Console (ringkas)
| Pertanyaan | Jawaban |
|---|---|
| Apakah aplikasi mengumpulkan/membagikan data pengguna? | **Ya, dikumpulkan** (hanya untuk fungsi aplikasi); **tidak dibagikan ke pihak ketiga** |
| Jenis data | *Info pribadi → Nama & Alamat email* (identitas sync Nextcloud/Google, opsional); *File & dokumen* (vault terenkripsi, opsional) |
| Tujuan | Fungsi aplikasi |
| Dienkripsi saat transit? | **Ya** (HTTPS/TLS, SSH) |
| Pengguna dapat meminta penghapusan? | **Ya** — data di perangkat & penyimpanan milik pengguna sendiri; lihat bagian *Retensi dan penghapusan* |
| Iklan / analitik | **Tidak ada** |

## Deklarasi layanan latar depan (`specialUse`)
GoShell memakai layanan latar depan *special use* selama pengguna membuka sesi SSH interaktif, transfer/editor SFTP,
koneksi database, atau port forwarding, agar koneksi yang sedang dipakai pengguna tidak diputus sistem ketika aplikasi
berpindah ke latar (mis. saat memilih file atau membuka aplikasi lain). Layanan berhenti otomatis ketika semua sesi
ditutup, dan selalu menampilkan notifikasi berjalan tanpa menampilkan alamat server.
