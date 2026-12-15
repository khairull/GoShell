# Listing Microsoft Store — GoShell SSH Client

Draf isian Partner Center (produk **GoShell SSH Client**, Store ID `9NLMVVDMN0VZ`). Bahasa listing: **Indonesia (id-ID)**,
sama dengan bahasa paket MSIX. Paket: `dist\GoShell-<versi>-Store.msixbundle` (`scripts\build-windows-store.ps1`).

## Properti

| Isian | Nilai |
|---|---|
| Kategori | Developer tools (alat pengembang) |
| Subkategori | Networking (bila tersedia) |
| URL kebijakan privasi | https://elkhair.my.id/kebijakan-privasi (tab GoShell) — bahan halaman di `docs/KEBIJAKAN-PRIVASI-WINDOWS.md` (masih versi 0.7.7: perlu ditambah bagian Agen AI & pembaruan in-app Store dari `docs/PRIVASI.md` sebelum 0.9.0). Cek di Partner Center bahwa URL ini sudah terisi |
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
• Dua panel, unggah/unduh folder dengan progres, chmod, seret berkas dari Explorer
• SFTP antar server: panel kiri bisa PC ini atau server lain; kirim berkas/folder langsung antar dua server
• Editor file bawaan dan "Buka dengan" — perubahan diunggah otomatis saat disimpan

DATABASE
• MySQL/MariaDB, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse
• Langsung, dengan TLS terverifikasi, atau lewat tunnel SSH
• Multi-tab, edit sel, diagram ERD, impor koneksi dari Navicat, TablePlus, DBeaver

AGEN AI (OPSIONAL)
• Pakai Claude Code, Codex, atau Antigravity CLI yang Anda pasang dan login sendiri untuk memeriksa dan mengelola server
• Setiap perintah agen menunggu persetujuan Anda (bisa diedit atau ditolak) dan tampil di tab terminal yang terlihat
• Kredensial server tetap di vault; rahasia di output disaring sebelum dikirim ke penyedia AI; aktivitas tercatat di Audit

API CLIENT
• Folder bertingkat, environment, impor/ekspor Postman, impor OpenAPI/Swagger (JSON/YAML) dan HAR
• Auth Basic, Bearer, JWT, OAuth2 (PKCE, refresh otomatis), Digest, NTLM, serta sertifikat klien (mTLS)
• Script pre-request & tes gaya Postman, WebSocket, dan Collection Runner dengan berkas data CSV/JSON

LAINNYA
• Port forwarding lokal, remote, dan dinamis
• Team: berbagi host terenkripsi end-to-end lewat Nextcloud, dengan halaman ringkasan, aset, anggota, dan usulan

KEAMANAN
• Buka vault dengan Windows Hello, kunci otomatis saat idle
• Audit log terenkripsi dan tahan-ubah, dengan ekspor CSV
• Mode anti-intip (jendela tidak ikut terekam saat berbagi layar)
• Sinkronisasi opsional: salinan vault terenkripsi ke Nextcloud atau Google Drive (folder data aplikasi) milik Anda

## Fitur produk (maks. 20, ≤ 200 karakter)
1. Terminal SSH dengan tab, split panel, dan broadcast perintah
2. Vault terenkripsi Argon2id + XChaCha20-Poly1305, buka dengan Windows Hello
3. SFTP dua panel dengan editor file bawaan dan transfer langsung antar dua server
4. Klien database: MySQL, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse
5. Jump host, proxy SOCKS5/HTTP, dan port forwarding L/R/D
6. Verifikasi fingerprint host baru dan TLS database terverifikasi
7. Audit log terenkripsi dan tahan-ubah
8. Sinkronisasi terenkripsi opsional ke Nextcloud atau Google Drive
9. Team: berbagi host terenkripsi end-to-end
10. API client ala Postman: folder, OAuth2/JWT/mTLS, script & tes, WebSocket, runner data, impor OpenAPI/HAR
11. Agen AI opsional (Claude Code, Codex, Antigravity CLI milik Anda) dengan persetujuan setiap perintah
12. Pembaruan aplikasi langsung dari dalam GoShell lewat Microsoft Store

## Kata kunci pencarian (maks. 7)
ssh, sftp, terminal, ssh client, database client, port forwarding, devops

## Riwayat submission
| Submission | Versi | Tanggal | Status |
|---|---|---|---|
| 1 | 0.7.7.0 | 2026-11-28 | Terbit |
| 2 | 0.8.2.0 | 2026-12-01 | Terbit |
| 3 | 0.9.0.0 | 2026-12-11 | Terbit (bundle dari `f2c621b`, termasuk sync Drive langkah 2; tag `v0.9.0`) |
| 4 | 0.9.1.0 | 2026-12-11 | Dikirim ke sertifikasi (schema vault 4 fase B, core 1.3.0; tag `v0.9.1`; hanya What's new yang diubah) |
| 5 | 0.9.3.0 | — | Bundle siap (`dist/GoShell-0.9.3-Store.msixbundle`, tag `v0.9.3`; mencakup 0.9.2 yang tidak dikirim); belum dikirim |

Update baru hanya bisa dibuat setelah submission sebelumnya selesai sertifikasi/terbit atau dibatalkan — cek status di
Partner Center dulu.

Submission 3 juga memperbarui: deskripsi (bagian Agen AI), 12 fitur produk, alasan `runFullTrust` versi bahasa Inggris
495 karakter (menyebut CLI agen AI & goshell-bridge.exe), dan *Notes for certification* (catatan lama + draf 0.9.0 di
bawah, digabung).

## Catatan rilis (What's new) — 0.9.3 (submission 5; 0.9.2 tidak dikirim)
Panjang: 734 karakter (batas 1.500). Identitas bundle sama dengan submission sebelumnya (`eLKhairDev.GoShellSSHClient`, publisher `CN=CB621AE3-…`), versi 0.9.3.0 > 0.9.1.0, x64 + ARM64, tanpa kapabilitas baru.
```
Versi 0.9.3
• Skrinsut terenkripsi: tombol kamera di semua menu dan Ctrl+Shift+S, juga dari terminal (teks layar ikut disimpan dengan rahasia disamarkan). Galeri untuk catatan, salin, ekspor, dan hapus.
• Samarkan & potong skrinsut sebelum dibagikan; hasilnya salinan baru.
• Buat laporan dari skrinsut: laporan sederhana (Markdown & HTML) atau disusun Agen AI (Claude Code, Codex, Antigravity) dengan persetujuan Anda.
• Isi password sudo otomatis kini juga bekerja di Ubuntu 25.10/26.04 (sudo-rs).
• Agen AI: tab tidak lagi berkedip saat agen bekerja; "Kembalikan ke agen" bisa dari ikon agen di tab atau bilah di atas terminal.
• Perbaikan: galeri skrinsut tidak lagi kosong saat memilih "Buat laporan…" atau mengganti filter menu.
```

## Catatan rilis (What's new) — 0.9.2 (tidak dikirim)
Panjang: 630 karakter (batas Partner Center 1.500). Deskripsi, fitur, alasan `runFullTrust` dan *Notes for
certification* tetap seperti submission 3 (tidak ada kapabilitas baru: skrinsut tanpa Windows.Graphics.Capture).
```
Versi 0.9.2
• Skrinsut terenkripsi: tombol kamera di semua menu dan Ctrl+Shift+S, juga dari terminal (teks layar ikut disimpan dengan rahasia disamarkan). Galeri untuk catatan, salin, ekspor, dan hapus.
• Samarkan & potong skrinsut sebelum dibagikan; hasilnya salinan baru.
• Buat laporan dari skrinsut: laporan sederhana (Markdown & HTML) atau disusun Agen AI (Claude Code, Codex, Antigravity) dengan persetujuan Anda.
• Isi password sudo otomatis kini juga bekerja di Ubuntu 25.10/26.04 (sudo-rs).
• Agen AI: tab tidak lagi berkedip saat agen bekerja; "Kembalikan ke agen" bisa dari ikon agen di tab atau bilah di atas terminal.
```

## Catatan rilis (What's new) — 0.9.1
Hanya What's new yang berubah; deskripsi, fitur, alasan `runFullTrust` dan *Notes for certification* tetap seperti
submission 3.
```
Versi 0.9.1
• Format vault diperbarui (schema 4) agar metadata diagram database dan data Team terbaru (anggota yang dikeluarkan Admin, koleksi API bersama) tidak hilang saat vault dibuka di perangkat lain.
• Perbarui GoShell di semua perangkat Anda (Windows, Android, Linux) ke versi terbaru. Versi lama akan meminta pembaruan alih-alih membuka vault yang sudah memakai fitur ini.
```

## Catatan rilis (What's new) — 0.9.0
Panjang: 1.357 karakter (batas Partner Center 1.500).
```
Versi 0.9.0
• Agen AI (opsional): pakai Claude Code, Codex, atau Antigravity CLI milik Anda untuk mengelola server. Setiap perintah menunggu persetujuan, rahasia di output disaring, dan aktivitas tercatat di Audit.
• SFTP antar server: panel kiri bisa PC ini atau server lain; kirim berkas/folder langsung antar dua server.
• API Client ala Postman: folder bertingkat, auth JWT/OAuth2 (PKCE, refresh otomatis)/Digest/NTLM, script pre-request & tes, WebSocket, Collection Runner dengan data CSV/JSON, impor OpenAPI YAML/Swagger/HAR, body biner, dan sertifikat klien (mTLS).
• Halaman Team baru: tab Ringkasan, Aset, Anggota, Usulan, dan Pengaturan.
• Host, snippet, dan key yang identik di pribadi & beberapa team tampil sebagai satu kartu.
• Penyimpanan vault lebih andal (aman saat disk penuh atau berkas terkunci) dan kompatibel dengan GoShell Android & Linux.
• Terminal: cari teks (Ctrl+Shift+F) dan link yang bisa diklik.
• Database: tombol Batal kueri, hasil MySQL bertahap, riwayat & kueri favorit terenkripsi.
• SFTP: timpa berkas lebih aman, konfirmasi konflik, seret dari Explorer. Keychain: impor key PEM/PKCS#8/PuTTY.
• Keamanan: kunci otomatis bawaan 15 menit, peringatan port forwarding terbuka, konfirmasi snippet berbahaya.
• Judul & toolbar halaman tetap terlihat saat daftar digulir.
• Pembaruan bisa dipasang langsung dari dalam aplikasi.
```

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
4. Submission options: alasan `runFullTrust` terbawa dari submission sebelumnya (maks. 500 karakter). Untuk 0.9.0
   ganti dengan teks baru di bagian *runFullTrust — alasan* (menyebut CLI agen AI & goshell-bridge), dan isi
   *Notes for certification* bila dipakai.
5. **Submit for certification** (beberapa jam s.d. 3 hari kerja; terbit otomatis setelah lolos).
6. Setelah terbit: cek versi di Tentang, tag git `vx.y.z`.

## Screenshot (min. 1, disarankan 4; 1366×768 atau lebih, PNG)
1. Daftar host (vault terbuka, tanpa data sensitif)
2. Terminal SSH dengan split panel
3. SFTP dua panel
4. Klien database dengan hasil query
5. (opsional, 0.9.0) Halaman Agen AI atau dialog persetujuan perintah agen — tanpa nama server/perintah asli

Gunakan data contoh — jangan tampilkan alamat server, username, atau password asli.

## Kemampuan terbatas: runFullTrust — alasan
GoShell SSH Client adalah aplikasi desktop (WinUI 3) yang membutuhkan full trust untuk fungsi intinya: menjalankan
OpenSSH bawaan Windows (ssh.exe) di pseudo-console (ConPTY) untuk sesi terminal, menangani prompt password/OTP SSH
melalui named pipe lokal (askpass), menyediakan proxy SOCKS/HTTP dan port forwarding lokal, serta membuka terminal lokal
PowerShell/CMD/WSL. Aplikasi tidak memasang driver atau layanan, tidak mengubah pengaturan sistem, dan tidak mengirim
telemetri; semua data pengguna disimpan terenkripsi di perangkat.

Catatan: teks di atas 534 karakter bila disatukan satu baris — melebihi batas 500, jadi yang tersimpan di Partner Center
kemungkinan versi yang lebih pendek. Cek di Submission options.

**Usulan untuk 0.9.0** (menambah CLI agen AI & goshell-bridge; **492 karakter**, dihitung tanpa baris baru):
```
GoShell SSH Client adalah aplikasi desktop WinUI 3 yang butuh full trust untuk: menjalankan ssh.exe bawaan Windows dan terminal PowerShell/CMD/WSL di ConPTY, prompt password/OTP SSH lewat named pipe lokal, proxy SOCKS/HTTP dan port forwarding, serta (opsional) menjalankan CLI agen AI yang dipasang pengguna dengan proses goshell-bridge.exe yang terhubung lewat named pipe lokal. Tidak memasang driver/layanan, tidak mengubah pengaturan sistem, tanpa telemetri; data terenkripsi di perangkat.
```

## Catatan untuk sertifikasi
- Aplikasi bisa diuji tanpa akun: saat pertama dibuka, buat vault baru dengan master password apa saja.
- Tanpa server SSH, fitur bisa dicoba lewat terminal lokal (PowerShell/CMD) dan klien SQLite (file lokal).
- Koneksi SSH ke server mana pun yang Anda miliki: tambah host (alamat, username, password) lalu connect;
  server baru menampilkan dialog verifikasi fingerprint.
- Login Nextcloud/Google hanya untuk sinkronisasi opsional dan tidak diperlukan untuk memakai aplikasi.

### DRAF — Notes for certification 0.9.0 (bahasa Inggris, untuk penguji Microsoft; belum dikirim, tinjau dulu)
```
- No account is needed: on first launch, create a new vault with any master password.
- Without an SSH server, try the local terminal (PowerShell/CMD) and the SQLite client (local file).
- "Agen AI" (AI agent) is optional. GoShell does not include or host any AI model and has no server of its own. The
  feature opens a terminal tab running a third-party command-line tool that the user installs and signs in to
  separately (Anthropic Claude Code, OpenAI Codex or Google Antigravity CLI). Text shown in that tab is generated by
  the user's chosen AI provider through that tool. If no such tool is installed, the page only shows install
  instructions and nothing is run.
- The AI tool can only reach the user's servers through GoShell (goshell-bridge.exe, local named pipe). Every command
  is shown in an approval dialog and runs only after the user approves it; secrets are filtered from output before it
  is returned to the AI tool, and all agent activity is written to the local encrypted audit log.
- In-app updates use the Microsoft Store API (StoreContext) only.
- The feature can be turned off with "agentAi.enabled": false in the local settings file.
```

## Rating usia (IARC) — jawaban yang diusulkan (perlu dikonfirmasi)
- Jenis: aplikasi (bukan game), alat produktivitas/pengembang
- Kekerasan, konten seksual, bahasa kasar, narkoba, judi: tidak ada
- Berbagi konten antar pengguna / chat: tidak ada (Team hanya berbagi data host terenkripsi antar anggota yang diundang)
- Berbagi lokasi: tidak ada
- Pembelian digital: tidak ada
- Akses internet tanpa batas (browser): tidak (koneksi hanya ke server yang ditambahkan pengguna)
- (0.9.0) Konten buatan AI: GoShell tidak memuat model AI; teks agen berasal dari CLI pihak ketiga yang dipasang
  pengguna. Bila Partner Center/IARC menanyakan AI generatif, jawab sesuai ini — **perlu diputuskan pengguna**
