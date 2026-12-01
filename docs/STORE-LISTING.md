# Listing Microsoft Store — GoShell SSH Client

Draf isian Partner Center (produk **GoShell SSH Client**, Store ID `9NLMVVDMN0VZ`). Bahasa listing: **Indonesia (id-ID)**,
sama dengan bahasa paket MSIX. Paket: `dist\GoShell-<versi>-Store.msixbundle` (`scripts\build-windows-store.ps1`).

## Properti

| Isian | Nilai |
|---|---|
| Kategori | Developer tools (alat pengembang) |
| Subkategori | Networking (bila tersedia) |
| URL kebijakan privasi | **perlu URL publik** — isi dari `docs/PRIVASI.md` (versi Store: tanpa updater) |
| Situs web | (opsional) |
| Kontak dukungan | email/URL dukungan |
| Persyaratan sistem | Windows 10 versi 2004 (build 19041) atau lebih baru; x64 / ARM64 |
| Harga | Gratis |

## Nama produk
GoShell SSH Client

## Deskripsi singkat (≤ 1000 karakter)
Klien SSH, SFTP, dan database untuk Windows yang berfokus pada keamanan. Semua host, password, dan SSH key tersimpan
di vault terenkripsi di perangkat Anda, dengan sinkronisasi opsional ke Nextcloud atau Google Drive milik sendiri.

## Deskripsi
GoShell SSH Client menggabungkan terminal SSH, SFTP, klien database, API client, SSH key, dan port forwarding dalam satu
aplikasi Windows yang dirancang dengan keamanan sebagai prioritas.

Semua data — host, password, SSH key, snippet, dan koneksi database — disimpan di perangkat Anda dalam vault terenkripsi
(Argon2id + XChaCha20-Poly1305). Master password tidak pernah disimpan atau dikirim. GoShell tidak memiliki server dan
tidak mengirim telemetri.

TERMINAL & HOST
• Terminal SSH modern (xterm) dengan tab dan panel terpisah, broadcast perintah ke banyak server
• Autentikasi password, SSH key, atau agent; jump host; proxy SOCKS5/HTTP
• Verifikasi fingerprint server baru — tidak ada penerimaan diam-diam
• Isi otomatis password sudo yang aman, snippet perintah, dan kamus CLI interaktif
• Terminal lokal PowerShell, CMD, dan WSL
• Info server dengan grafik live dan cek pembaruan paket server

SFTP
• Dua panel, unggah/unduh folder dengan progres, chmod
• Editor file bawaan dan "Buka dengan" — perubahan diunggah otomatis saat disimpan

DATABASE
• MySQL/MariaDB, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse
• Langsung, dengan TLS terverifikasi, atau lewat tunnel SSH
• Multi-tab, edit sel, diagram ERD, impor koneksi dari Navicat, TablePlus, DBeaver

LAINNYA
• API client (impor Postman/OpenAPI)
• Port forwarding lokal, remote, dan dinamis
• Team: berbagi host terenkripsi end-to-end lewat Nextcloud

KEAMANAN
• Buka vault dengan Windows Hello, kunci otomatis saat idle
• Audit log terenkripsi dan tahan-ubah, dengan ekspor CSV
• Mode anti-intip (jendela tidak ikut terekam saat berbagi layar)
• Sinkronisasi opsional: salinan vault terenkripsi ke Nextcloud atau Google Drive (folder data aplikasi) milik Anda

## Fitur produk (maks. 20, ≤ 200 karakter)
1. Terminal SSH dengan tab, split panel, dan broadcast perintah
2. Vault terenkripsi Argon2id + XChaCha20-Poly1305, buka dengan Windows Hello
3. SFTP dua panel dengan editor file bawaan
4. Klien database: MySQL, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse
5. Jump host, proxy SOCKS5/HTTP, dan port forwarding L/R/D
6. Verifikasi fingerprint host baru dan TLS database terverifikasi
7. Audit log terenkripsi dan tahan-ubah
8. Sinkronisasi terenkripsi opsional ke Nextcloud atau Google Drive
9. Team: berbagi host terenkripsi end-to-end
10. API client dengan impor Postman dan OpenAPI

## Kata kunci pencarian (maks. 7)
ssh, sftp, terminal, ssh client, database client, port forwarding, devops

## Riwayat submission
| Submission | Versi | Tanggal | Status |
|---|---|---|---|
| 1 | 0.7.7.0 | 2026-11-28 | Terbit |
| 2 | 0.8.2.0 | 2026-12-01 | Dikirim ke sertifikasi |

## Catatan rilis (What's new) — 0.8.2
```
Versi 0.8.2
• Database: diagram ERD menyimpan posisi, warna, grup, dan keterangan tabel/kolom; ekspor Kamus Data (Word & Markdown), DBML, dan DDL lengkap.
• Database: snapshot skema & Schema Diff (live atau snapshot) dengan draf SQL migrasi sesuai jenis database.
• Terminal: Sorot Otomatis untuk mewarnai log (error, IP, tanggal, kode HTTP, path) mirip ccze.
• Terminal: pengaturan font (termasuk JetBrains Mono & Nerd Font bawaan), ukuran tersimpan, tema baru Neon, Kontras Tinggi, dan Hacker.
• Keamanan: melihat kata sandi tersimpan kini wajib master password atau Windows Hello, dengan durasi tampil yang bisa diatur.
• Team: item baru dari Admin tidak lagi hilang saat sinkron; data team otomatis dibersihkan saat team dibubarkan atau anggota dikeluarkan.
• API Client: tampilan baru dan perbaikan respons yang tertahan.
• Info server: cek pembaruan paket untuk lebih banyak distro (dnf/yum, zypper, pacman, apk, dan lainnya).
• Kamus CLI: shortcut kustom bisa direkam dan dikirim ke terminal.
• Perbaikan tampilan tombol jendela.
```

## Langkah rilis ke Store (ringkas)
1. `scripts\build-core-windows.ps1`, lalu `scripts\build-windows-store.ps1 -Version x.y.z` (muat env OAuth Google dulu); commit versi `Package.appxmanifest`.
2. Partner Center → GoShell SSH Client → **Start update** → Packages: unggah `.msixbundle` (paket lama otomatis dihapus saat Save).
3. Store listings → Indonesian (Indonesia) → isi *What's new* → Save. Bahasa listing hanya Indonesia.
4. Submission options: alasan `runFullTrust` terbawa dari submission sebelumnya (maks. 500 karakter).
5. **Submit for certification** (beberapa jam s.d. 3 hari kerja; terbit otomatis setelah lolos).
6. Setelah terbit: cek versi di Tentang, tag git `vx.y.z`.

## Screenshot (min. 1, disarankan 4; 1366×768 atau lebih, PNG)
1. Daftar host (vault terbuka, tanpa data sensitif)
2. Terminal SSH dengan split panel
3. SFTP dua panel
4. Klien database dengan hasil query

Gunakan data contoh — jangan tampilkan alamat server, username, atau password asli.

## Kemampuan terbatas: runFullTrust — alasan
GoShell SSH Client adalah aplikasi desktop (WinUI 3) yang membutuhkan full trust untuk fungsi intinya: menjalankan
OpenSSH bawaan Windows (ssh.exe) di pseudo-console (ConPTY) untuk sesi terminal, menangani prompt password/OTP SSH
melalui named pipe lokal (askpass), menyediakan proxy SOCKS/HTTP dan port forwarding lokal, serta membuka terminal lokal
PowerShell/CMD/WSL. Aplikasi tidak memasang driver atau layanan, tidak mengubah pengaturan sistem, dan tidak mengirim
telemetri; semua data pengguna disimpan terenkripsi di perangkat.

## Catatan untuk sertifikasi
- Aplikasi bisa diuji tanpa akun: saat pertama dibuka, buat vault baru dengan master password apa saja.
- Tanpa server SSH, fitur bisa dicoba lewat terminal lokal (PowerShell/CMD) dan klien SQLite (file lokal).
- Koneksi SSH ke server mana pun yang Anda miliki: tambah host (alamat, username, password) lalu connect;
  server baru menampilkan dialog verifikasi fingerprint.
- Login Nextcloud/Google hanya untuk sinkronisasi opsional dan tidak diperlukan untuk memakai aplikasi.

## Rating usia (IARC) — jawaban yang diusulkan (perlu dikonfirmasi)
- Jenis: aplikasi (bukan game), alat produktivitas/pengembang
- Kekerasan, konten seksual, bahasa kasar, narkoba, judi: tidak ada
- Berbagi konten antar pengguna / chat: tidak ada (Team hanya berbagi data host terenkripsi antar anggota yang diundang)
- Berbagi lokasi: tidak ada
- Pembelian digital: tidak ada
- Akses internet tanpa batas (browser): tidak (koneksi hanya ke server yang ditambahkan pengguna)
