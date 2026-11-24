# Kebijakan Privasi GoShell untuk Android

Berlaku untuk aplikasi **GoShell** (`id.my.elkhair.goshell`) versi 1.0.0 ke atas. Melengkapi kebijakan umum di
[PRIVASI.md](PRIVASI.md). Pengembang: eLKhair dev · Kontak: ykhair765@gmail.com

## Ringkasan
- GoShell **tidak memiliki server**, **tidak menampilkan iklan**, dan **tidak mengirim analitik/telemetri**.
- Semua data Anda disimpan di perangkat dalam **vault terenkripsi** (Argon2id + XChaCha20-Poly1305).
- Pengembang **tidak dapat membaca** data Anda, termasuk salinan vault yang disinkronkan.

## Data yang disimpan di perangkat
| Data | Lokasi | Perlindungan |
|---|---|---|
| Host, password, SSH key, snippet, port forwarding, koneksi database, kunci server tepercaya (known hosts) | Folder privat aplikasi | Vault terenkripsi dengan master password Anda |
| Kunci vault untuk buka dengan sidik jari | Folder privat aplikasi | Dibungkus kunci Android Keystore (hardware, StrongBox bila ada); hanya bisa dipakai setelah verifikasi biometrik |
| App password GoCloud | Folder privat aplikasi | Dienkripsi kunci Android Keystore |
| Audit log (kejadian keamanan) | Folder privat aplikasi | Terenkripsi & berantai, **tidak** disinkronkan |
| Preferensi tampilan (keyboard, baris tombol) | Folder privat aplikasi | Tidak berisi rahasia |

- Master password **tidak pernah** disimpan atau dikirim.
- **Backup Android** (Google One) dan **transfer perangkat** dinonaktifkan untuk seluruh data aplikasi.
- **Screenshot dan rekam layar diblokir** di semua layar GoShell.
- Keyboard terminal bawaan GoShell bekerja di dalam aplikasi, sehingga ketikan perintah/password tidak melewati
  keyboard pihak ketiga. Saat memakai keyboard sistem, GoShell meminta keyboard tidak mempelajari ketikan.

## Data yang dikirim (hanya atas tindakan Anda)
| Tujuan | Data | Kapan |
|---|---|---|
| Server SSH/database yang Anda tambahkan | Kredensial login server tersebut, perintah yang Anda ketik, file yang Anda unggah | Saat Anda membuka terminal, SFTP, forwarding, atau database |
| **GoCloud / Nextcloud** pilihan Anda | Salinan vault **terenkripsi** (`GoShell/vault.goshell`) | Bila sync GoCloud diaktifkan |
| **Google Drive** akun Anda | Salinan vault **terenkripsi** di folder data aplikasi (`appDataFolder`, tidak terlihat di Drive biasa) | Bila sync Google Drive diaktifkan |
| Google (login) | Alamat email akun Google untuk identitas sync | Saat Anda menghubungkan Google Drive |
| Host yang Anda periksa di menu Alat | Sambungan TCP/TLS dan permintaan DNS | Saat Anda menjalankan alat jaringan |

**Izin Google yang diminta:** `openid`, `email` (identitas akun) dan `drive.appdata` (hanya folder data milik GoShell).
GoShell **tidak dapat** membaca file Google Drive Anda yang lain. Akses dapat dicabut kapan saja di
https://myaccount.google.com/permissions.

**GoCloud/Nextcloud:** GoShell memakai *app password* khusus (Login Flow v2); password akun Anda tidak pernah
dimasukkan ke aplikasi. App password dapat dicabut di Nextcloud → Settings → Security, atau dengan tombol
*Putuskan* di GoShell.

## Izin Android dan alasannya
| Izin | Alasan |
|---|---|
| Internet | Menghubungi server SSH/database dan penyimpanan sync pilihan Anda |
| Biometrik | Membuka vault dengan sidik jari/wajah (opsional) |
| Layanan latar depan & notifikasi | Menjaga sesi SSH, transfer SFTP, dan port forwarding tetap tersambung saat aplikasi di latar; notifikasi tidak menampilkan nama/alamat server |
| Perangkat di sekitar / akses jaringan lokal (Android 16+) | Menjangkau server di jaringan lokal/kantor (mis. 10.x, 172.16.x, 192.168.x). **Tidak dipakai untuk lokasi** |

GoShell tidak meminta izin lokasi, kontak, kamera, mikrofon, atau penyimpanan. File dipilih sendiri oleh Anda
melalui pemilih file Android.

## Keamanan
- Kunci server baru harus Anda verifikasi (fingerprint SHA-256) sebelum tersambung; kunci yang berubah ditolak.
- Koneksi database memvalidasi sertifikat TLS secara bawaan.
- Vault terkunci otomatis setelah 1 menit di latar atau 5 menit tanpa sentuhan.
- Server tidak dapat menulis ke clipboard perangkat Anda (OSC 52 diabaikan).

## Retensi dan penghapusan
- Data di perangkat terhapus saat aplikasi di-uninstall atau datanya dibersihkan.
- Salinan vault di GoCloud/Google Drive tetap milik Anda; hapus file `GoShell/vault.goshell` di Nextcloud, atau
  hapus data aplikasi GoShell di Google Drive → Setelan → Kelola aplikasi.
- Karena pengembang tidak menyimpan data Anda, tidak ada data yang perlu dimintakan penghapusannya ke pengembang.

## Anak-anak
GoShell adalah alat administrasi server untuk pengguna dewasa/profesional dan tidak ditujukan untuk anak-anak.

## Perubahan kebijakan
Perubahan akan dicantumkan di halaman ini beserta tanggalnya. Terakhir diperbarui: 22 November 2026.

---

# Fitur GoShell untuk Android

**GoShell** — klien SSH aman untuk Android, satu vault dengan GoShell Windows.

## Deskripsi singkat (Play Store, maks. 80 karakter)
Klien SSH aman: terminal, SFTP, port forwarding & vault terenkripsi tersinkron.

## Deskripsi lengkap
GoShell adalah klien SSH untuk administrator server dan tim keamanan (CSIRT) dengan fokus keamanan.
Semua host, password, dan SSH key tersimpan dalam vault terenkripsi dan bisa disinkronkan dengan GoShell Windows
lewat GoCloud (Nextcloud) atau Google Drive Anda sendiri — tanpa server pihak ketiga.

**Terminal "rasa Linux"**
• Emulasi xterm-256color: vim, htop, tmux, mc tampil benar
• Keyboard terminal GoShell (Ctrl, Alt, Esc, Tab, panah, simbol) — ketikan tidak melewati keyboard pihak ketiga
• Baris tombol ekstra, dukungan keyboard fisik & pintasan, Samsung DeX/tablet
• Banyak tab sesi, pinch untuk zoom font, snippet perintah satu sentuh
• Jump host dan proxy SOCKS5/HTTP

**Keamanan**
• Vault Argon2id + XChaCha20-Poly1305, buka dengan sidik jari (Android Keystore)
• Verifikasi fingerprint server; kunci server tepercaya ikut tersinkron antarperangkat
• Kunci otomatis, screenshot diblokir, tanpa backup cloud, tanpa iklan & telemetri
• Audit log terenkripsi berantai dengan ekspor CSV

**Sinkronisasi**
• GoCloud / Nextcloud (Login Flow v2, app password yang bisa dicabut)
• Google Drive (folder data aplikasi, akses minimal `drive.appdata`)
• Pulihkan vault di perangkat baru dalam hitungan detik

**Alat kerja**
• SFTP: jelajah, unggah/unduh, buat folder, ganti nama, hapus
• Port forwarding lokal (-L), remote (-R), dan SOCKS (-D)
• Info server: CPU, memori, disk, load secara langsung
• Klien database: PostgreSQL, MySQL/MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse — langsung atau lewat tunnel SSH
• Alat jaringan: ping TCP, DNS, cek sertifikat TLS

GoShell tidak menyertakan shell lokal; bila Termux terpasang, tersedia tombol untuk membukanya.

## Jawaban "Keamanan data" Play Console (ringkas)
| Pertanyaan | Jawaban |
|---|---|
| Apakah aplikasi mengumpulkan/membagikan data pengguna? | **Ya, dikumpulkan** (hanya untuk fungsi aplikasi); **tidak dibagikan** |
| Jenis data | *Info pribadi → Alamat email* (identitas sync Google, opsional); *File & dokumen* (vault terenkripsi, opsional) |
| Tujuan | Fungsi aplikasi |
| Dienkripsi saat transit? | **Ya** (HTTPS/TLS, SSH) |
| Pengguna dapat meminta penghapusan? | **Ya** — data di perangkat & penyimpanan milik pengguna sendiri; lihat bagian *Retensi dan penghapusan* |
| Iklan / analitik | **Tidak ada** |

## Deklarasi layanan latar depan (specialUse)
GoShell memakai layanan latar depan *special use* selama pengguna membuka sesi SSH interaktif, transfer SFTP, atau
port forwarding, agar koneksi yang sedang dipakai pengguna tidak diputus sistem ketika aplikasi berpindah ke latar
(mis. saat memilih file atau membuka aplikasi lain). Layanan berhenti otomatis ketika semua sesi ditutup, dan selalu
menampilkan notifikasi berjalan.
