# Catatan Rilis — GoShell untuk Linux

Seluruh perubahan penting untuk **GoShell Linux** (`id.my.elkhair.goshell`) dicatat di berkas ini.

---

## [Belum dirilis]

## [0.9.0-macos] — 2026-12-26

### Baru — Sinkron Team: tanya dulu (`team.rs`, `lib/teamSync.ts`, `TeamSync*.svelte`)
- Bawaannya Mati: perubahan dari team tidak langsung diterapkan. Bilah pemberitahuan dan tanda di menu Team muncul;
  tombol Lihat menampilkan rinciannya, Nanti menyembunyikan bilah. Periode otomatis bisa dipilih di halaman Team.
- Mengedit host yang punya pembaruan tertunda menawarkan "Sinkronkan dulu" (hanya team yang mengubah host itu) atau
  "Tetap edit".
- Perubahan sendiri yang gagal terkirim (berbagi, kembalikan ke pribadi, peran, keputusan usulan) dicoba lagi otomatis,
  dan pesannya mengatakan bila belum terkirim.
- Tiap team disinkronkan terpisah: satu team yang gagal tidak menghentikan team lain, dan pemberitahuan akses team
  dicabut tetap muncul.
- Folder team yang hilang di server dihitung paling banyak sekali per 10 menit. Data team baru dihapus dari perangkat
  setelah foldernya hilang sekitar 20 menit atau lebih, bukan karena beberapa kali menyimpan saat server terganggu.
- Padanan Windows `74282ef` dan `74a134e`.

### Baru — Catatan per host, tahap 1 (`model.rs`, `vault.rs`)
- Core membaca dan mempertahankan catatan host dari perangkat lain (schema 5). Belum ada antarmuka yang menulisnya.
  Catatan bersifat pribadi: tidak masuk bundel Team dan tidak terbaca agen AI.
- Catatan ikut terhapus setiap kali host-nya terhapus, termasuk lewat team atau sinkron dari perangkat lain.

### Diperbaiki — Terminal (`terminal_reply.rs`, `lib/inputHistory.ts`, `TerminalPane.svelte`)
- Perintah panel CLI dan snippet saat broadcast sampai tepat sekali di setiap tab (dulu berulang sebanyak jumlah tab).
- Jawaban prompt kata sandi, passphrase, atau OTP tidak lagi masuk riwayat perintah tab.
- Balasan otomatis terminal (laporan fokus, posisi kursor, warna) tidak lagi dihitung sebagai ketikan pengguna, sehingga
  tab agen AI tidak dianggap diambil alih saat berpindah jendela.
- Layar yang ditinggalkan sesi terputus (termasuk vim atau htop) tidak tertimpa sesi penggantinya. Sambung ulang otomatis
  hanya untuk gangguan koneksi; login yang ditolak tidak diulang.
- Dialog OTP tertutup sendiri bila sesinya sudah berakhir.

### Diperbaiki — Suntingan & perubahan dari perangkat lain (`lib/mergeEdit.ts`, `lib/drafts.ts`)
- Editor host, koneksi database, snippet, tunnel, dan API Client hanya menimpa isian yang Anda ubah; perubahan yang masuk
  lewat sinkron selagi editor terbuka tetap dipertahankan. Kueri tersimpan dan riwayat SQL digabung, bukan ditimpa.
- Suntingan yang belum disimpan (host, database, tunnel, snippet, berkas SFTP, SQL, request API) tidak hilang saat vault
  dikunci. Password host dan database tidak ikut disimpan, dan semuanya hanya di memori.
- Editor teks SFTP bertanya dulu bila berkas di server berubah sejak dibuka.

### Diperbaiki — Database (`db.rs`, `databases.rs`, `DatabaseWorkspace.svelte`)
- Editan dan impor tabel disimpan utuh atau tidak sama sekali.
- Perintah berhenti bila gagal pindah database, dan PostgreSQL disambungkan ulang ke database yang dipilih, sehingga
  perintah tidak lagi bisa mengenai database lain.
- Dump SQL memakai DDL dan literal dari server; nilai dikutip menurut aturan tiap engine. Kolom generated/computed
  dilewati dan nilai kolom identity dipertahankan, sehingga hasilnya bisa dipulihkan.
- Primary key kini benar-benar dikenali: tabel dengan kolom JSON, BLOB, atau FLOAT bisa disunting dan dihapus barisnya.
  Sel biner yang ditampilkan tidak utuh tidak bisa disunting. Angka untuk kolom BIT MySQL/MariaDB tersimpan benar.
- Baris tabel yang tabnya ditutup atau gagal dimuat tidak tertinggal di bawah nama tabel lain; editan yang belum disimpan
  ditanyakan dulu sebelum dibuang.
- Perintah simpan utuh, dump, DDL, dan relasi masuk daftar izin aplikasi (`desktop-api.toml`); sebelumnya ditolak di
  aplikasi asli. `tests/permissions.test.mjs` menjaganya.
- Tabel di schema bernama `main` atau `default` tidak lagi tertukar dengan tabel senama di schema lain saat disunting,
  diimpor, difilter, atau di-dump. Kunci yang tidak ikut tampil di hasil tidak dipakai untuk mencari baris.
- Tambah kolom di SQL Server berhasil.
- Menyunting sel berisi beberapa baris tidak lagi menggabungkan barisnya. Dump SQL selalu memakai filter yang sama dengan
  baris di layar. Kolom SQLite tanpa tipe bisa disunting dan difilter lagi, dan angkanya tetap tersimpan sebagai angka.
- Perintah satu sesi berjalan bergiliran. Pindah database di PostgreSQL tidak membatalkan transaksi yang masih terbuka.

### Diperbaiki — SFTP, vault, Team, API Client
- Transfer langsung antarserver (berkas dan folder) kini berhasil; dulu selalu gagal karena jalur tujuannya salah.
- Transfer antarserver tetap terlihat, bisa dibatalkan, membawa izin berkas asal, dan berhenti sebelum mengunduh bila
  nama itu sudah ada di tujuan. Folder dengan nama yang hanya beda huruf besar/kecil ditolak dengan pesan jelas bila
  disk Mac tidak bisa menyimpan keduanya.
- Unggah dan unduh mempertahankan izin berkas: kunci rahasia tidak menjadi terbaca pengguna lain dan skrip tetap bisa
  dijalankan. Folder yang diunggah tidak lagi tertutup untuk pengguna lain (dulu selalu 0700).
- Editor teks SFTP mempertahankan akhir baris berkas (CRLF tidak lagi berubah menjadi LF).
- Suntingan berkas tetap disimpan sebagai draf bila sambungan putus dan editornya ditutup.
- Suntingan berkas yang belum disimpan hanya bisa dilanjutkan setelah tersambung ke host asalnya, dan tidak terbuang bila
  sambungannya hilang. Beberapa suntingan sekaligus tetap tersimpan.
- Log sesi yang masih terbuka diberi waktu selesai saat vault dikunci.
- Unggahan ditulis ke berkas sementara lalu diganti nama: berkas lama tetap utuh bila transfer putus.
- Ganti master password dibatalkan utuh di semua penyedia cloud bila salah satu unggahan gagal, atau disusulkan pada
  sinkron berikutnya. Selama ada salinan cloud yang masih memakai password lama, peringatan tetap tampil dan sinkronnya
  dicoba lagi tiap 30 detik.
- Master password yang diganti beberapa kali selama satu cloud tertinggal tidak lagi membuat sinkron ke cloud itu macet.
- Data API Client yang gagal disimpan tidak hilang saat pindah halaman; penyimpanannya diulang saat halaman dibuka lagi.
- Hanya Ketua yang bisa mengundang anggota team. Penggabungan perubahan team diperbarui mengikuti core Windows.
- Header rahasia dan isi request API Client tidak ikut dikirim bila server mengalihkan ke host lain. Menyimpan request
  hanya menimpa bagian yang diubah, dan mengikuti koleksi yang diganti nama di perangkat lain.
- Padanan Windows `74a134e..fc28c3d`.

### Diperbaiki — Antarmuka tidak memakai regex lookbehind (`highlight.js`)
- WebKit bawaan macOS 12 dan 13.0–13.2 (sebelum Safari 16.4) menolak lookbehind saat modul dimuat, sehingga tampilan
  aplikasi bisa kosong. Aturan warna kode HTTP dan path ditulis ulang dengan hasil yang sama.

## [0.8.9-macos] — 2026-12-21

### Diperbaiki — Agen AI: perintah beberapa baris & kebocoran shell (`ai/text.rs`, `agent/hub.rs`, `AgentApproval.svelte`)
- Perintah agen kini dijalankan di subshell `( … )`, bukan grup `{ … }`: `set -e`, `exit`, `cd`, dan `export` dari satu
  perintah tidak lagi tertinggal di shell tab (dulu `set -e` yang tertinggal menutup tab saat perintah berikutnya gagal).
  Persiapan tab (PAGER, HISTCONTROL) tetap di shell yang sama. Deskripsi alat `jalankan` dan petunjuk agen menjelaskan
  bahwa `cd`/`export` tidak bertahan antarperintah.
- Penanda "pengguna mengedit perintah" hanya muncul bila isinya benar-benar berubah; beda CRLF, baris baru di akhir, atau
  spasi di ujung baris bukan editan, dan yang dijalankan tetap teks asli agen.
- Dialog persetujuan menampilkan jumlah baris ("Perintah (13 baris, dijalankan utuh di subshell):") dan kotak perintah
  lebih tinggi. Padanan perbaikan Windows `e4bba5c`.

### Diubah — Cek update paket tidak login ke server bukan Linux/Unix (`api.rs`)
- "Cek update paket" pada host ber-OS Windows, RouterOS, Cisco IOS, FortiOS, atau JunOS langsung dilewati dengan pesan,
  tanpa login SSH.

### Baru — Cek update paket semua host, satu server sekali jalan (`HostsPage.svelte`, `lib/hostUpdates.ts`)
- Tombol "Cek update" di halaman Hosts memeriksa host terpilih, atau semua host yang tampil bila tidak ada yang dipilih,
  satu per satu dengan jeda 2 detik (tidak ada login SSH beruntun/paralel). Salinan host yang sama di beberapa team
  dicek sekali; server bukan Linux/Unix dilewati tanpa login.
- Status per kartu: Menunggu → Sedang dicek… → hasil (✓ Terbaru, ↑ N update, ↻ Perlu reboot, Cek gagal, Dilewati),
  rinciannya di tooltip. Hasil disimpan lokal sehingga badge tetap ada setelah aplikasi dibuka ulang.
- Baris progres di atas daftar host ("Cek update paket · server N dari M", nama server yang sedang dicek) dengan tombol
  Hentikan: server yang sedang dicek dibiarkan selesai, sisanya kembali ke hasil sebelumnya. Padanan Windows `e4bba5c`.

## [0.8.8-macos] — 2026-12-19

### Diperbaiki — Label antarmuka macOS (`App.svelte`)
- Sidebar build macOS dulu menampilkan "Linux Client". Kini label memakai nama OS yang berjalan (`osName` dari
  `isMac`): sidebar "macOS Client", footer layar sambutan, kartu terminal native, layar terminal kosong, judul Tentang,
  palet perintah, keterangan Shell Sistem, dan contoh nama SSH key. Tampilan Linux tidak berubah.

### Ditambahkan — Kebijakan privasi macOS (`docs/PRIVASI-MACOS.md`, `scripts/landing-macos.html`)
- Dokumen privasi Bahasa Indonesia + Inggris yang dicocokkan dengan perilaku aplikasi; halaman unduhan `/mac/`
  menautkan https://elkhair.my.id/kebijakan-privasi/#goshell-linux-macos.

## [0.8.7-macos] — 2026-12-18

### Ditambahkan — Ikon mata & indikator kekuatan master password (`PasswordField.svelte`, `StrengthMeter.svelte`)
- Ikon mata (tampilkan/sembunyikan) di semua kolom master password: buka/buat vault (+ konfirmasi), pulihkan vault dari
  GoCloud/Nextcloud dan Google Drive (termasuk password lama cabang perangkat lain), ganti master password (lama, baru,
  ulangi), dan pembuka keyring. Kolom ini kosong saat dibuka, jadi bisa diintip tanpa verifikasi; selama skrinsut diambil
  kolom yang sedang terlihat disembunyikan lagi.
- Indikator kekuatan (bar + Sangat lemah … Sangat kuat + satu petunjuk) saat membuat vault dan mengganti master password.
  Algoritma di `src-tauri/src/password_strength.rs` (perintah `password_strength`), port 1:1 `PasswordStrength.cs` Windows:
  entropi per karakter dikurangi kata umum (juga leet), urutan abc/123/qwerty, karakter berulang, dan tahun; panjang < 10
  maksimal "Lemah". Hasil dibandingkan dengan versi C# pada 22 contoh (skor, bit, petunjuk identik). Hanya petunjuk: aturan
  wajib tetap minimal 10 karakter. Format vault/core tidak berubah.

### Diperbaiki — Agen AI: host yang sama di beberapa team tidak lagi dobel (`agent/servers.rs`, `copies.rs`)
- Host yang dibagikan ke dua team (salinan identik di vault, satu per team) dulu tampil dua kali di `daftar_server`, dan
  `jalankan` dengan label itu ditolak karena labelnya kembar. Kini agen memakai kelompok salinan identik (setara
  `AppModel.Copies.cs` Windows): satu baris per kelompok dengan keterangan "milik Team: A, B"; yang dipakai menyambung
  adalah salinan utama (pribadi, lalu team yang dikelola Ketua/Admin, lalu yang terbaru). Status "tersambung", tab agen yang
  dipakai ulang, dan hasil uji non-POSIX dihitung dari salinan mana pun.
- Salinan berlabel sama tetapi isinya berbeda tetap entri terpisah, diberi akhiran sumber `web-01 (Team A)` /
  `web-01 (Pribadi)`, lalu `#<id6>` bila masih kembar. Nama ini dipakai di parameter `server`, audit, dan persetujuan.
- Kunci salinan (`src-tauri/src/copies.rs`, rahasia hanya dibandingkan lewat hash) siap dipakai halaman Host nanti.
  Format vault/core tidak berubah. Tes: `cargo test -p goshell` 86 lulus (+7).

## [0.8.6-macos] — 2026-12-17

### Ditambahkan — Skrinsut terenkripsi + laporan (`src-tauri/src/screenshots/`, `ScreenshotsPage.svelte`)
- Port Skrinsut tahap 4 dari branch windows (`docs/RENCANA-SKRINSUT.md`). Ikon kamera di bilah atas memotret sesuai
  konteks: terminal aktif di halaman Terminal, selain itu tampilan halaman. Panah di sebelahnya: tampilan, seluruh jendela,
  terminal aktif, salin ke clipboard, galeri, buat laporan. Menu klik kanan terminal: "Skrinsut terminal".
- Pintasan sama dengan Windows: `Ctrl+Shift+S` = terminal (bila fokus di terminal) atau tampilan ini; `Ctrl+Shift+Alt+S` =
  seluruh jendela. Akibatnya **panel Snippets pindah ke `Ctrl+Shift+P`** (sebelumnya `Ctrl+Shift+S`).
- Gambar diambil dari webview GoShell sendiri (`webkit_web_view_get_snapshot`, lalu dipotong ke area yang diminta), tanpa
  portal/izin tangkap layar sistem. Skrinsut terminal juga menyimpan teks layar yang terlihat, disaring `redact_secrets`.
- Berkas `.gsshot` (AES-256-GCM, kunci turunan kunci rekaman vault) di `<data>/screenshots/yyyy-MM/yyyyMMdd-HHmmss.gsshot`,
  format sama dengan Windows/Android (`crates/goshell-core/src/shot.rs`). Masa simpan bawaan 90 hari / 1024 MB; dibersihkan
  setiap kali mengambil skrinsut dan menyimpan pengaturan.
- Galeri (Logs → Skrinsut): kisi gambar mini per hari, saring, lihat, catatan, salin gambar ke clipboard (GTK), ekspor PNG
  (dengan peringatan; tidak boleh ke folder data aplikasi), hapus, pengaturan (masa simpan, batas, salin otomatis, folder
  laporan). **Samarkan** (kotak hitam padat) dan **potong** selalu menghasilkan salinan terenkripsi baru; teks terminal asal
  hanya ikut bila dicentang.
- Laporan dari skrinsut terpilih (Pekerjaan / Insiden / Perubahan / Bebas): folder `~/Documents/GoShell/Laporan/<tanggal>-<judul>/`
  (folder Dokumen XDG) berisi `gambar/NN-<id>.png` dan `bahan.md`. Laporan sederhana menulis `laporan.md` + `laporan.html`.
  Laporan dengan Agen AI menulis `TUGAS-LAPORAN.md` di folder kerja agen lalu membuka tab agen dengan prompt awal dan
  `--add-dir <folder laporan>`. Isi teks sama dengan `ReportBuilder.cs` Windows.
- Alat MCP agen: `daftar_skrinsut` (metadata saja), `ambil_skrinsut` (maks 20, dengan persetujuan; PNG ditulis ke
  `<data>/agent/<agen>/skrinsut/<token8>/`, dihapus saat agen berhenti), `skrinsut_terminal` (hanya tab server milik agen,
  dengan persetujuan, ditolak saat diambil alih). Kartu persetujuan menampilkan daftar gambar dan peringatan.
- Audit: `screenshot.take/redact/delete/export/cleanup`, `report.create`, `ai.screenshot.list/read/take`.
- Tes: `screenshots::{report,snap}::tests`, `screenshots::tests`, `agent::hub_shots::tests`,
  `agent::hub::tests::skrinsut_daftar_ambil_dan_potret_tab_milik_agen`, `launcher::tests::prompt_awal_laporan_per_agen`
  (`cargo test -p goshell` dengan `GOSHELL_BRIDGE_BIN`: 79 lulus). Diuji di aplikasi (WSLg): potret tampilan/jendela/terminal,
  galeri, catatan, samarkan, potong, salin ke clipboard (manual dan otomatis), ekspor PNG lewat dialog GTK, pengaturan (path
  relatif ditolak), laporan sederhana, audit. Alat MCP baru diuji dengan tes hub (belum dengan CLI agen sungguhan).

### Diperbaiki — auto-isi password sudo di Ubuntu 25.10+/26.04 (sudo-rs) (`src-tauri/src/sudo_guard.rs`)
- Ubuntu 25.10+ memakai sudo-rs. Prompt-nya `[sudo: authenticate] Password:` (tanpa nama user), sehingga sebelumnya tidak dikenali
  dan password tidak diisi otomatis.
- Prompt sudo-rs kini dikenali (grup `rs`) dan diisi bila perintah diketik dari prompt rumah `user@host` sesi itu dan panel
  tidak bersarang (ssh/telnet). User lain (`Password for bob:`) tetap ditolak (OtherUser); prompt asing atau sesi bersarang
  tetap minta konfirmasi.
- Pesan gagal sudo-rs (`Authentication failed`, `incorrect authentication attempts`) melucuti pengisian, jadi password salah
  tidak diisi ulang.
- Commit yang sama dengan branch macos (`b8269df`, di-cherry-pick), setara dengan perbaikan Windows `35883af`.
  Tes: `sudo_guard::tests::sudo_rs_diisi_di_rumah_ditolak_untuk_user_lain_dan_prompt_asing` (`cargo test -p goshell`: 71 lulus).

### Ditambahkan — halaman unduhan folder rilis (`scripts/rilis-linux.mjs`)
- Sejak 2026-12-11, `https://goshell.elkhair.my.id/linux/` memakai halaman unduhan bergaya GoShell, bukan daftar isi folder bawaan Apache,
  dan `.htaccess` berisi `Options -Indexes`. Tanpa itu, berkas apa pun yang ditaruh di folder rilis (sisa unggahan, cadangan)
  akan terlihat publik.
- `rilis-linux.mjs` kini juga menulis `index.html` (dari templat `scripts/landing-linux.html`) dan `.htaccess` di folder paket.
  Nama paket, versi, arsitektur, ukuran berkas, tanggal, kunci publik rilis, dan sidik jarinya diisi otomatis.
  Semua nilai di-escape, dan penanda templat yang tidak punya nilai membuat rilis gagal.
- Opsi baru `--landing-only --public-key <kunci.pub>`: memeriksa berkas rilis lalu menulis ulang halaman tanpa menandatangani ulang.
- Tes: `tests/rilis-linux.test.mjs` (isi halaman, sidik jari sama dengan `ssh-keygen -l`, ukuran, escape).
  Templat menghasilkan halaman 0.8.6 yang identik dengan yang sudah diunggah.

## [0.8.6-linux] — 2026-12-11

### Diubah — schema vault 4 fase B (`crates/goshell-core`)
- Fase A sudah sampai ke semua perangkat pengguna: Windows 0.9.0 (core 1.2.0), Android 1.2.0, dan Linux 0.8.4. Dirilis bersamaan dengan Windows 0.9.1 (core 1.3.0).
  Karena itu core kini menulis `schema` 4 saat field yang dibuang core schema 3 diisi:
  - `SCHEMA_DB_META = 4` di `set_db_meta` (`db_meta_*`).
  - `SCHEMA_TEAM_SYNC = 4` lewat `mark_team_sync`, untuk `api_shared_at` (bundle Ketua/Admin dan `team_set_api_shared`),
    `pending_removals` (Admin mengeluarkan anggota), dan `missing_share_syncs` (share team hilang).
- Titik tulis lain tidak berubah: `SCHEMA_KNOWN_HOSTS` dan `SCHEMA_TEAM` tetap 3.
- Akibatnya core schema 3 (Android ≤ 1.1.2, Windows ≤ 0.8.x, Linux ≤ 0.8.3) kini menolak vault itu dengan
  `VaultTooNew`, alih-alih membuang `db_meta_*` dan field Team saat menyimpan ulang.
- Tes `fase_a_*` diganti tes `fase_b_*` (vault.rs, team.rs) dan `fase_b_hanya_set_db_meta_menulis_schema_4`
  (tests/compat_vault.rs).

## [0.8.5-linux] — 2026-12-11

### Diperbaiki — pemasangan pembaruan tanpa polkit
- Di sistem tanpa layanan polkit (misalnya WSL tanpa systemd), `pkexec` selalu gagal (kode 127) dan pemasangan dilaporkan
  "otorisasi tidak diberikan". Kini pkexec dilewati bila bus sistem D-Bus tidak ada, dan kode 127 tidak lagi dianggap batal:
  folder paket dibuka dan panel Pembaruan menampilkan perintah `sudo apt install '<paket terverifikasi>'` dengan tombol
  "Salin perintah". Kode 126 (dialog ditutup/ditolak) tetap dilaporkan sebagai batal.

## [0.8.4-linux] — 2026-12-11

### Ditambahkan — pembaruan otomatis dari sumber rilis sendiri
- Kunci rilis Ed25519 Linux dibuat; kunci privatnya disimpan di luar repo. Kunci publiknya ikut di-build
  (`src-tauri/release-public-key.pub`).
- Alamat manifest `latest-linux.json` bawaan diisi saat build lewat `GOSHELL_UPDATE_URL` atau berkas
  `../goshell-linux-release.env` (`wsl-build-deb.sh`, `wsl-build-appimage.sh`).
- Selama pengguna belum mengatur sumber sendiri, sumber bawaan dipakai dan diperiksa otomatis tiap 6 jam. Sumber yang
  diatur pengguna tidak ditimpa, dan bisa dikembalikan ke bawaan (`update_use_builtin`).
- "Pasang pembaruan" kini memasang paket .deb terverifikasi lewat `pkexec apt-get install`, lalu menawarkan mulai ulang
  (`update_restart`). Untuk AppImage dan build pengembang, folder paket tetap dibuka untuk dipasang manual.
- Tes: kunci publik bawaan valid; sumber manual tidak ditimpa bawaan (dengan dan tanpa `GOSHELL_UPDATE_URL`).

### Diperbaiki — sinkronisasi Google Drive dengan Windows/Android
- Sebelumnya Linux hanya menulis snapshot `goshell-vault-<uuid>.goshell`, sedangkan Windows/Android hanya membaca dan
  menimpa `vault.goshell`.
  - Perubahan dari Linux tidak pernah sampai ke perangkat Windows/Android.
  - Perubahan Windows/Android setelah unggahan Linux pertama diabaikan Linux.
  - "Bersihkan riwayat" bisa menghapus `vault.goshell`.
- Sekarang (`crates/goshell-core/src/drive.rs`, `sync.rs`):
  - `vault.goshell` selalu dianggap head, jadi selalu diunduh dan digabung. Ini juga berlaku bila snapshot lama
    mencatatnya sebagai induk.
  - `vault.goshell` tidak lagi dicatat sebagai induk snapshot baru.
  - Setelah snapshot diunggah, `vault.goshell` ditimpa dengan vault gabungan yang sama (`publish_legacy`). Bila berkas
    itu belum ada, berkas baru dibuat.
  - `prune` tidak pernah menghapus `vault.goshell`.
  - Sync hanya mengunggah bila ada lebih dari satu cabang snapshot, `vault.goshell` belum ada, atau salinan di Drive
    tertinggal. Pasangan snapshot + `vault.goshell` tidak memicu unggahan berulang.
- Windows/Android tidak perlu diubah. Perubahan Windows yang tertimpa di `vault.goshell` tidak hilang: datanya masih ada
  di vault lokal Windows dan digabung lagi pada sync berikutnya, sama seperti antar-perangkat Windows.
- **Tes:**
  - `drive_linux_dan_windows_saling_melihat_perubahan`: satu akun Drive dipakai Windows (`vault.goshell`) dan Linux
    bergantian, termasuk sync tanpa perubahan dan bersihkan riwayat.
  - Tes `heads` untuk snapshot lama yang mencatat `vault.goshell` sebagai induk.
  - Server Drive tiruan kini mendukung `PATCH`.

### Dokumentasi — usulan modul core bersama (Tahap 7, L5)
- `docs/USULAN-CORE-BERSAMA-L5.md` membandingkan `telnet.rs`, `recording.rs`, `sftp_tree.rs`, `sftp_resume.rs`,
  `drive.rs`, dan `forwarding_client.rs` dengan padanannya di Windows/Android, lalu mengusulkan urutan pemindahan.
  Belum ada kode yang dipindah.
- **Temuan:** sinkronisasi Google Drive Linux tidak kompatibel dengan Windows/Android.
  - Linux menulis snapshot `goshell-vault-<uuid>.goshell`, sedangkan Windows/Android hanya membaca dan menimpa
    `vault.goshell`.
  - Akibatnya perubahan Linux tidak sampai ke perangkat lain, dan perubahan Windows/Android setelah unggahan Linux pertama
    diabaikan Linux.
  - Nextcloud/GoCloud tidak terdampak. Usulan perbaikan ada di §3 dokumen tersebut; belum dikerjakan.

### Diubah — schema vault 4, fase A (Tahap 6, L2)
- **Core sekarang membaca vault schema 4 tetapi belum pernah menulisnya** (`VAULT_SCHEMA = 4`), sama dengan core
  Windows 1.2.0. Dengan begitu, vault yang nanti ditulis versi fase B tidak membuat Linux terkunci.
- **Penanda schema yang ditulis tidak berubah.** Saat known host ditambahkan atau data Team dibuat, vault tetap ditandai
  schema 3 (`SCHEMA_KNOWN_HOSTS`, `SCHEMA_TEAM`), bukan schema tertinggi yang bisa dibaca. Versi lama yang hanya mengenal
  schema 3 (Android 1.1.1, Linux 0.8.3) tetap bisa membuka vault dari Linux.
- Aturan schema lengkap disalin ke dokumentasi `VAULT_SCHEMA` di `model.rs`, sama dengan Windows.
- **UI:** galat `vault_too_new` menampilkan pesan yang sama dengan platform lain: "Vault dibuat versi GoShell yang lebih
  baru — perbarui aplikasi. Vault di perangkat ini tidak diubah." Angka schema ditampilkan di akhir pesan.
- **Tes:**
  - Tes `fase_a_*` di `vault.rs` dan `team.rs` disalin dari Windows. Tes ini memeriksa bahwa semua operasi tulis
    (termasuk Team, `pending_removals`, `remove_requests`, `api_shared_at`) tidak pernah menulis schema > 3, dan bahwa
    vault schema 4 bisa dibuka dan digabung tanpa schema-nya turun.
  - Tes `vault_skema_lebih_baru_ditolak` diperketat: berkas lokal dan memori tidak berubah saat vault ditolak.
  - `tests/compat_vault.rs`, `tests/compat/raw.rs`, dan fixture `tests/fixtures/vault_kompat/` disalin dari Windows
    (`.gitignore` membuka pengecualian untuk fixture `.goshell` berpassword uji). Hasil: 11/11.
  - `tests/vault-too-new.test.mjs`.
- **Belum:** core Android masih `VAULT_SCHEMA = 3`. Fase B (titik tulis menulis 4) menunggu rilis fase A di ketiga
  platform.

### Ditambahkan — paritas fungsi database dengan core Windows (L12)
- **Batal kueri dihentikan di server.** Sebelumnya tombol Batal hanya membuat aplikasi berhenti menunggu: kueri tetap berjalan
  di server, dan koneksi MySQL bisa rusak karena kueri dihentikan di tengah jalan. Kini `DbSession::cancel` (port dari core
  Windows) membuka koneksi kedua lewat tunnel yang sama dan menjalankan `pg_cancel_backend(pid)` (PostgreSQL) atau
  `KILL QUERY id` (MySQL/MariaDB), atau memakai interrupt handle (SQLite). Kueri berakhir dengan galat `cancelled`
  ("Kueri dibatalkan") dan koneksi tetap bisa dipakai. `db_cancel` memakai pembatalan token lama sebagai cadangan untuk
  SQL Server, Redis, MongoDB, ClickHouse, atau bila server menolak. Pada batas waktu 60 detik, kueri juga dihentikan di server
  sebelum sesi ditutup. Hasil pembatalan dicatat di audit (`db.cancel`).
- **DDL asli di tab Struktur.** Perintah baru `db_table_ddl` (`DbSession::table_ddl`): `SHOW CREATE TABLE` untuk MySQL/MariaDB
  dan `sqlite_master` untuk SQLite, jadi index, foreign key, engine, dan charset ikut. Engine lain tetap memakai DDL yang disusun
  dari struktur kolom; label pratinjau menyebut sumbernya.
- **Relasi Foreign Key.** Perintah baru `db_foreign_keys` (`DbSession::foreign_keys`, struct `DbRelation`) untuk PostgreSQL,
  MySQL/MariaDB, SQL Server, dan SQLite; tab Struktur menampilkan relasi masuk/keluar tabel. Dibanding Windows: PostgreSQL
  memakai `pg_constraint` (FK komposit tidak menjadi perkalian silang kolom), SQLite mengisi kolom tujuan yang merujuk
  PRIMARY KEY, dan kueri bantu tidak dicatat satu per satu di audit.
- `supply_next_otp` (Windows) tidak di-port: broker autentikasi interaktif Linux sudah meneruskan setiap prompt OTP/MFA ke UI.
- **Verifikasi (2026-12-10):** tes baru `crates/goshell-core/tests/db_sqlite_tools.rs` (pembatalan kueri SQLite, DDL, FK
  tunggal & komposit); `cargo test --locked -p goshell-core` di Windows (lib 69/69 + semua tes integrasi), di WSL `goshell-ubuntu`
  lib 70/70 + `db_sqlite_tools` 2/2, `cargo test -p goshell` (Tauri) 22/22 di WSL, `npm run check`
  0 error, `npm test` 29/29. **Belum diuji:** pembatalan di server PostgreSQL/MySQL sungguhan dan kueri FK PostgreSQL/SQL Server
  (tidak ada server uji), serta tampilan UI.

### Diperbaiki — `npm test` lintas shell
- Pola berkas tes di skrip `test` kini dikutip (`node --test "tests/*.test.mjs"`), sehingga glob selalu diekspansi oleh Node
  (didukung sejak Node 21; proyek memakai Node 22 lewat `.node-version`), bukan oleh shell. Hasilnya sama di `sh`/`bash` Linux,
  `cmd.exe`, dan PowerShell Windows. Folder `tests/ui` (Playwright) tetap tidak ikut.
- **Verifikasi (2026-12-10, Windows, Node 26):** `npm ci` bersih, `npm test` 27/27 lolos (lewat `npm` maupun `sh`),
  `npm run check` (svelte-check) 0 error/0 peringatan.

### Ditambahkan — Agen AI, bagian 5: antarmuka (Tahap 5, L10 tuntas)
- Menu sidebar **Agen AI** (`src/components/AgentPage.svelte`, padanan `Views/AgentPage.cs`):
  - Katalog Claude Code, Codex, dan Antigravity dengan status terpasang/berjalan, lokasi program, petunjuk instal, dan
    tombol **Buka tab**. Peringatan bila `GOSHELL_AGENT_AI=0` atau `goshell-bridge` tidak ditemukan.
  - Daftar agen berjalan beserta tab servernya (perintah yang sedang berjalan, status diambil alih) dan tombol **Hentikan**
    (kill switch).
  - Riwayat perintah agen 7 hari dari audit `ai.*`. Hash output dan path socket disembunyikan di sini, tetapi tetap ada di
    halaman Audit.
  - Ringkasan cara kerja dan pengaman.
- Kartu persetujuan (`AgentApproval.svelte`, padanan `AgentApproval.cs`):
  - Isinya: server, lencana kelas (BERBAHAYA/SENSITIF/TIDAK PASTI/baca-saja), alasan agen, perintah yang bisa diedit, dan
    peringatan kebijakan.
  - Tidak bisa ditutup dengan Esc atau klik di luar, dan Enter tidak langsung menyetujui. Tombol Jalankan berwarna merah
    untuk perintah berbahaya.
  - Ditutup otomatis bila backend membatalkan permintaan (batas waktu atau agen dihentikan).
- Tab:
  - Tab agen (`agent:<id>`) memakai ID tab sebagai ID sesi, supaya tombol Hentikan dan menutup tab berfungsi sebagai kill
    switch.
  - Tab server yang dibuka agen (event `agent-open-tab`) memakai ID sesi dari hub. ID ini tetap dipakai walau fingerprint
    host perlu dipercaya dulu.
  - Tab server itu diletakkan di kiri tab agen dan split aktif. Tab agen tetap aktif.
  - Bilah tab menampilkan penanda agen. Tombol **Kembalikan ke agen** muncul untuk tab yang diambil alih, dan **Batalkan**
    (Ctrl+C) untuk perintah yang sedang berjalan.
- Perintah IPC `agent_catalog`. Mengunci vault mengosongkan status agen dan kartu persetujuan di UI.

### Diperbaiki
- `TerminalPane`: tab yang tersambung di latar tidak lagi merebut fokus keyboard. Sebelumnya tab server yang dibuka agen
  mengambil fokus dari tab agen, sehingga ketikan pengguna bisa dianggap mengambil alih tab server.

### Diuji — Agen AI, bagian 5
- Playwright `tests/ui/agent.spec.ts` dengan fixture IPC dan event tiruan: katalog, membuka tab agen, tab server
  berdampingan (termasuk setelah fingerprint dipercaya), kartu persetujuan (edit, tolak, ditutup backend), kembalikan,
  batalkan, dan hentikan.
- `svelte-check` 0 galat, `npm test` 29/29, WSL `cargo test -p goshell` 67/67.
- Tujuh tes Playwright lama gagal, sama persis di HEAD sebelum perubahan ini (tes usang, bukan regresi).

### Ditambahkan — Agen AI, bagian 4: peluncur tab agen (Tahap 5, L10)
- `src-tauri/src/agent/launcher.rs` — padanan `AgentLauncher.cs`: tab jenis `agent:claude` / `agent:codex` /
  `agent:antigravity` menjalankan CLI agen resmi (login milik CLI-nya sendiri) di PTY lokal, dengan env
  `GOSHELL_BRIDGE_PIPE` (path socket) / `_TOKEN` / `_AGENT` dan folder kerja `<data>/agent/<agen>` (0700) berisi
  petunjuk `CLAUDE.md` / `AGENTS.md` / `GEMINI.md` (teks sama dengan Windows). PID PTY dicatat sebagai akar verifikasi
  bridge; menutup tab agen = kill switch.
  - Claude Code: konfigurasi MCP per peluncuran `mcp-<token8>.json` (0600, dihapus saat agen berhenti) +
    `--disallowedTools Bash(ssh:*) Bash(scp:*) Bash(sftp:*) Bash(rsync:*)`.
  - Codex: server MCP lewat `-c mcp_servers.goshell.*` (hanya sesi itu; `~/.codex/config.toml` tidak diubah).
  - Antigravity: hanya entri `goshell` di `~/.gemini/config/mcp_config.json` yang ditambahkan/dicabut; entri lain, urutan,
    dan izin berkas dipertahankan; berkas JSON rusak tidak ditimpa; entri `goshell` buatan pengguna (bukan
    `goshell-bridge`) dan milik jendela GoShell lain yang masih hidup dibiarkan; sisa crash dibersihkan saat aplikasi
    mulai. Satu tab Antigravity per aplikasi.
  - Program dicari di PATH lalu folder instal umum (`~/.local/bin`, `~/.claude/local`, `~/.npm-global/bin`, …) karena
    aplikasi desktop sering mendapat PATH pendek; pesan jelas bila belum terpasang.
- `local.rs`: `LocalTerminal::open_command` (program, argumen, env tambahan, folder kerja) dan `pid()`.
- **Paket:** `scripts/siapkan-bridge.sh` membangun `goshell-bridge` rilis sebagai `externalBin` Tauri; skrip .deb dan
  .AppImage memasangnya di `/usr/bin/goshell-bridge` (paket .deb gagal dibangun bila biner itu tidak ada).
- **Tes:** 6 tes peluncur (program belum terpasang, konfigurasi Claude/Codex, penyuntingan konfigurasi Antigravity yang
  menjaga entri lain, berkas rusak, pembersihan sisa crash) + uji rantai sungguhan PTY → `goshell-bridge` → socket →
  hub. WSL: `cargo test -p goshell` 67/67.

### Ditambahkan — Agen AI, bagian 3: hub eksekusi perintah (Tahap 5, L10)
- `src-tauri/src/agent/hub.rs` — padanan `AgentHub.cs`: alat `daftar_server` (label saja; OS non-POSIX, milik Team,
  tersambung, tab milik agen), `jalankan`, `baca_layar`, `status_tab` dengan alur dan teks hasil yang sama dengan
  Windows: tolak OS non-POSIX / karakter tersembunyi / perintah interaktif sebelum dialog → kartu persetujuan (bisa
  diedit; hasil edit dinilai ulang) → buka tab SSH di samping tab agen → tunggu prompt → persiapan tab sekaligus uji
  shell POSIX → ketik perintah berbungkus nonce → `selesai` / `masih_berjalan` / `menunggu_input` / `diambil_alih` /
  dibatalkan. Ketikan pengguna di tab agen = menjawab prompt; saat diam atau Ctrl+C = ambil alih; kill switch mencabut
  token, menghentikan perintah aktif (Ctrl+C), dan melepas semua tab. Audit `ai.exec` (kelas, exit, durasi, hash
  output), `ai.denied`, `ai.tab.open`, `ai.takeover`, `ai.release`, `ai.interrupt`, `ai.kill` — detail disaring rahasia.
- `src-tauri/src/agent/stream.rs` — **beda dari Windows:** penanda OSC 133 C/D bernonce dan penyembunyi gema baris
  pembungkus dikerjakan di backend (Windows di `term.js`), karena semua output PTY/SSH Linux lewat Rust. Penanda yang
  terpotong antar-potongan data ditangani; output dirender dengan emulasi baris (`\r` menimpa) agar bilah progres tidak
  menumpuk; penanda bernonce lain diabaikan; gema dilepas lagi bila penanda tidak datang 5 detik, buffer 64 KiB penuh,
  atau pengguna mengetik.
- `src-tauri/src/agent/glue.rs` — runtime agen dimulai saat pertama dibutuhkan; tab terminal & audit vault lewat
  `Workspace`; event UI `agent-open-tab`, `agent-approval`, `agent-approval-closed`, `agent-flash`, `agent-changed`;
  perintah IPC `agent_status`, `agent_approval_answer`, `agent_stop`, `agent_give_back`, `agent_interrupt`. Kartu
  persetujuan satu per satu, kedaluwarsa 5 menit = ditolak. **Mengunci vault atau menutup aplikasi mencabut semua agen**
  dan menutup socket bridge. Dimatikan dengan `GOSHELL_AGENT_AI=0`.
- `sessions.rs`: output tab yang dikendalikan agen lewat hub, saluran `inject` untuk gema yang dilepas, ketikan
  pengguna diteruskan ke hub, tab ditutup diberitahukan; `TerminalEntry::agent_write` mengetik atas nama agen (ikut
  dilacak SudoGuard seperti `AgentType` Windows).
- **Tes:** 11 tes aliran (penanda terpotong per 1–7 byte, nonce palsu, gema, render, pemotongan) + 10 tes hub dengan
  terminal tiruan (alur lengkap, output tersaring, persetujuan ditolak/diedit, penolakan kebijakan, shell non-POSIX,
  masih berjalan → `status_tab`, menunggu input, ambil alih & Ctrl+C, kill switch & tab agen ditutup, `baca_layar` &
  tab agen lain). WSL: `cargo test -p goshell` 60/60.
- Belum terlihat di aplikasi: UI (kartu persetujuan, pembuka tab dari `agent-open-tab`) dan peluncur CLI agen menyusul.

### Diperbaiki — SudoGuard tidak mengenali prompt kata sandi tanpa awalan `[sudo]`
- Pola `generic_prompt_re` (`src-tauri/src/sudo_guard.rs`) memakai nama grup `u` dua kali — sah di .NET (asal port dari
  `SudoGuard.cs` Windows) tetapi ditolak crate `regex`, sehingga `unwrap()` panik setiap kali prompt bukan `[sudo] …`
  diperiksa. Panik tertangkap `catch_unwind` di `sessions.rs`, jadi terminal tidak macet, tetapi prompt `Password:` dan
  `password for <user>:` tidak pernah memicu isi otomatis/konfirmasi. Pola kini memakai satu grup dengan arti yang sama.
  Ditemukan lewat `cargo clippy` (lint `invalid_regex`), yang kini tidak lagi berhenti dengan error.
- **Tes:** semua pola SudoGuard harus valid, pengenalan prompt tanpa awalan, `Password:` → konfirmasi,
  `password for admin:` dari prompt rumah → diisi. WSL: `cargo test -p goshell` 38/38. Windows & Android tidak terdampak.

### Ditambahkan — Agen AI, bagian 2: bridge Unix socket (Tahap 5, L10)
- `src-tauri/src/agent/bridge.rs` — Bridge Host Linux (padanan pipe di `AgentHub.cs`): JSON-RPC 2.0 per baris lewat
  Unix socket di `$XDG_RUNTIME_DIR/goshell/` (folder 0700 yang diperiksa pemilik & bukan symlink, socket 0600), batas
  pesan 256 KiB, definisi 4 alat MCP yang sama dengan Windows (`daftar_server`, `jalankan`, `baca_layar`, `status_tab`),
  isi alat diteruskan ke trait `ToolHost` (hub, bagian berikutnya).
- `hello` wajib dan diperiksa berlapis: token per peluncuran yang belum dicabut, UID klien (`SO_PEERCRED`) sama dengan
  pengguna aplikasi, PID klien turunan proses tab agen pemilik token, satu token satu koneksi hidup. Kill switch
  (`Bridge::revoke`) langsung menutup koneksi, termasuk saat alat sedang berjalan.
- `src-tauri/src/agent/proctree.rs` — rantai induk dari `/proc/<pid>/stat` (nama proses berisi spasi/kurung aman) dengan
  cek waktu mulai, sehingga PID induk yang sudah mati lalu dipakai ulang tidak dianggap induk.
- `crates/goshell-bridge` (anggota workspace) — `src/main.rs` sama persis dengan `bridge/src/main.rs` di branch windows;
  sudah mendukung Unix socket sejak awal.
- **Tes:** 13 tes baru (izin socket/folder, token salah, tanpa hello, bukan turunan tab agen, PID tab agen belum ada,
  satu token satu koneksi, kill switch saat alat berjalan, JSON rusak, pesan terlalu besar, urai `/proc`, PID daur ulang)
  plus uji ujung ke ujung dengan biner `goshell-bridge` sungguhan (mode `call` dan MCP stdio) bila `GOSHELL_BRIDGE_BIN`
  diisi — CI `linux:tauri` kini membangun biner itu. WSL: `cargo test -p goshell` 35/35.
- Modul hanya dikompilasi di Linux (`#[cfg(target_os = "linux")]`) dan belum disambungkan ke UI.

### Ditambahkan — Agen AI, bagian 1: kebijakan perintah & pengaman di core Rust (Tahap 5, L10)
- Modul baru `crates/goshell-core/src/ai/` (`pub mod ai`), port dari GoShell Windows 0.8.5 sesuai `RENCANA-AGEN-AI.md` §0.2
  (kebijakan dipindah ke core agar satu sumber untuk semua platform):
  - `ai::policy` — `classify` (kelas baca-saja / normal / sensitif / tidak pasti / berbahaya / interaktif, dari
    `AgentPolicy.cs`), `command_danger_reason` (`CommandSafety.cs`), `unsupported_os` (server non-POSIX ditolak).
  - `ai::text` — `hidden_chars_reason` (karakter kontrol, Tab, Unicode tak terlihat/pembalik arah, spasi tidak standar
    ditolak), `visible`, `wrap` (pembungkus bernonce + OSC 133), `ENV_COMMAND` (persiapan tab + uji shell POSIX + riwayat
    shell), `for_agent` (buang ANSI, saring rahasia, potong kepala+ekor), deteksi prompt shell/input, `server_name`.
  - `ai::redact` — `redact_secrets` (`SecretRedact.cs`: kunci PEM, token berformat dikenal, `kunci=nilai`, `--password x`,
    `mysql -pX`, `define()`, `IDENTIFIED BY`, hash crypt) dan `log_redact` (`LogRedact.cs`).
- Pola regex dipindah apa adanya; karena versi C# memakai lookaround/backreference, core kini memakai `fancy-regex`
  (plus `regex` dan `unicode-properties` untuk kategori Unicode). Bila mesin regex menyerah, hasilnya selalu ke arah yang
  lebih ketat (perintah dianggap cocok aturan; teks disamarkan seluruhnya).
- **Tes:** `ai::tests` — port `AgentPolicyTests.cs`: tabel kasus klasifikasi yang sama persis (≥189 perintah), pembungkus,
  output untuk agen (termasuk pemotongan teks multibyte), karakter tersembunyi, 19 contoh kebocoran + 5 teks biasa, OS
  non-POSIX, deteksi prompt, persiapan tab. `cargo test -p goshell-core --lib` 79/79 di Windows.
- Tidak menyentuh vault, format data sinkron, atau `TeamBundle` (konfigurasi agen tetap lokal per perangkat, §8). Belum ada
  yang memakai modul ini dari aplikasi; bridge, backend Tauri, dan UI menyusul di bagian berikutnya.
- **Lintas platform:** Windows masih memakai versi C#. Saat core disatukan, Windows bisa memanggil `ai::*` lewat UniFFI;
  sampai itu, perubahan aturan wajib diterapkan di kedua tempat dan tabel kasus uji harus tetap sama.

### Perapian — format core Rust disamakan (Tahap 4, L4 / F0 penyatuan core)
- `crates/goshell-core/rustfmt.toml` baru (`edition = "2024"`), isinya harus sama di ketiga core (Windows `core/`, Android `core/`).
- Satu commit **format saja** (`cargo fmt -p goshell-core`): 9 berkas, tanpa perubahan perilaku. Terbesar `team.rs`, `tests/team_nextcloud.rs`,
  `server_info.rs`, `keys.rs`. Tes core 69/69 tetap lolos di Windows, tes integrasi tetap terkompilasi.
- **`api_store.rs` sengaja tidak dirapikan:** berkas itu wajib identik byte demi byte dengan `goshell/core/src/api_store.rs`
  (`ARSITEKTUR-LINUX.md` §5), dan versi Windows belum dirapikan. Jangan jalankan `cargo fmt` yang mengubahnya sebelum Windows ikut
  dirapikan; setelah itu keduanya akan identik lagi.
- **Temuan saat mengukur:** dokumen rencana menganggap Windows sudah punya `rustfmt.toml`; ternyata belum, dan core Windows belum
  di-`cargo fmt`. Selisih Windows↔Linux (semua berkas core kecuali `api_store.rs`): 5.707 baris sebelum; **7.646 setelah hanya Linux
  dirapikan** (naik sementara); **3.649 bila Windows juga dirapikan** (`vault.rs` 1.575 → 1.057). Manfaatnya baru didapat setelah
  Windows dan Android memasang `rustfmt.toml` yang sama dan membuat commit format masing-masing.

### Ditambahkan — CI GitLab untuk branch `linux` (Tahap 3, L8)
- `.gitlab-ci.yml` baru, satu stage `test`, berjalan untuk push ke `linux`, merge request, dan tag `*-linux`:
  - `core:test` (`rust:1`): `cargo test --locked -p goshell-core --lib`.
  - `linux:frontend` (`node:22`): `npm ci`, `npm run check`, `npm test`.
  - `linux:tauri` (`rust:1` + WebKitGTK 4.1, GTK 3, AppIndicator, librsvg, libsecret, libudev): `cargo test --locked -p goshell`
    dengan `dist/index.html` kosong.
- **Tidak ada rahasia di CI** dan CI **tidak** membangun `.deb`: paket butuh OAuth client Google yang disuntikkan saat build lokal,
  dan rilis tetap ditandatangani lokal (§3.3). Job `core:kompat` (probe lintas core) belum dibuat karena butuh branch `windows`
  dan `android`.
- `.gitignore`: `/.cargo-home/` dan `/.npm/` (cache CI).
- **Belum diverifikasi di GitLab:** ketersediaan runner di GitLab internal (cermin) belum dicek; YAML hanya diurai lokal.
  Perintah job `linux:tauri` diuji di WSL `goshell-ubuntu` (22/22 lolos), `linux:frontend` di Windows (29/29), `core:test` di
  Windows (69/69).

### Ditambahkan — tanda tangan rilis Linux (Tahap 3, L9)
- **Masalah:** `SHA256SUMS-linux.txt` tidak bertanda tangan, dan belum ada alat untuk membuat manifest yang dibaca updater
  (`src-tauri/src/updater.rs` sudah hanya menerima envelope `{"manifest","signature"}` yang diverifikasi `verify_release_signature`).
- **Baru:** `scripts/rilis-linux.mjs` membuat dari paket `.deb`:
  `SHA256SUMS-linux.txt`, `SHA256SUMS-linux.txt.sig` (`ssh-keygen -Y sign -n goshell-release`), dan `latest-linux.json`
  (envelope manifest untuk updater: `product`, `version`, `notes`, `platforms.linux-amd64.{url,sha256,size}`). Keduanya memakai
  kunci Ed25519 dan namespace yang sama dengan core (`release.rs`), lalu diverifikasi ulang dengan `ssh-keygen -Y verify`.
  Opsi `--verify-only` memeriksa berkas rilis yang sudah ada. Pemeriksaan: nama paket `GoShell_<x.y.z>_<arch>.deb` tanpa
  prerelease, header `.deb`, ukuran 1 KB–256 MB (batas updater), `--base-url` HTTPS tanpa kredensial dan diakhiri `/`,
  kunci dari proyek lain ditolak (`assertNewSigningKey`), dan `<kunci>.pub` wajib ada.
- `scripts/wsl-build-deb.sh` menghapus `SHA256SUMS-linux.txt.sig` dan `latest-linux.json` lama saat membangun ulang (checksum baru
  membatalkan tanda tangan lama) dan menampilkan perintah penandatanganan.
- **Tes:** `tests/rilis-linux.test.mjs` (kunci uji sekali pakai: format envelope, kunci lain, manifest diubah, paket diubah,
  URL tidak aman, kunci proyek lain). Tes Rust `updater::signature_tests::envelope_dari_skrip_rilis_diterima_updater` memakai
  fixture `src-tauri/tests/fixtures/latest-linux-uji.json` + `kunci-rilis-uji.pub` yang dibuat skrip ini (kunci privatnya dibuang),
  jadi format Node ↔ Rust dijamin cocok.
- **Belum:** kunci rilis Ed25519 untuk Linux belum dibuat, sehingga 0.8.3 belum bertanda tangan. Updater juga belum punya alamat
  dan kunci publik bawaan (pengguna mengisinya di panel Pembaruan).

### Tes — perilaku core yang menjadi standar lintas platform (Tahap 2, L1)
Tidak ada perubahan perilaku; tes baru mengunci perilaku yang sudah ada agar tidak mundur saat core disatukan.
- `vault::tests::audit_key_dari_remote_disimpan_dan_sama_antarperangkat` — `audit_key` dari perangkat lain menandai
  `local_changed`, ditulis ke berkas, dan `recording_key()` sama di kedua perangkat setelah vault dibuka ulang.
- `vault::tests::merge_gagal_simpan_tidak_mengubah_memori` — pola `staged` di `merge_data`: bila simpan gagal, host dari remote
  tidak masuk ke memori; setelah berkas pulih, merge yang sama berhasil.
- `vault::tests::simpan_atomik_tanpa_sisa_dan_izin_ketat` — tidak ada sisa `<vault>.<uuid>.tmp`; di Unix berkas vault dan `.bak1`
  berizin 0600, foldernya 0700. Tes `failed_persist_does_not_commit_a_host_in_memory` kini juga memastikan berkas sementara dihapus
  bila rename gagal.
- `sync::drive::wire_tests::sync_menggabung_semua_snapshot_drive_bersamaan` — dua perangkat mengunggah snapshot Drive bersamaan
  (dua *head*); `Vault::sync` di perangkat ketiga mengunduh keduanya (`download_all`), menggabungkan host dari keduanya, lalu
  mengunggah satu snapshot gabungan yang menutup kedua cabang. Server Drive tiruan dipindah ke helper `mock_drive()`, dan tes Drive
  dijalankan berurutan karena `TEST_BASE` dipakai bersama.
- **Verifikasi (2026-12-10):** `cargo test -p goshell-core --lib` 68/68 lolos di Windows; tes `vault::` dan `sync::` 24/24 lolos di
  WSL `goshell-ubuntu` (termasuk pemeriksaan izin 0600/0700 yang hanya berjalan di Unix).

### Uji kompatibilitas vault (Tahap 2, L3)
- `scripts\uji-kompat-vault.ps1` (repo Windows, `windows@9fb7274`) dijalankan 2026-12-10 terhadap core Linux working tree
  (`linux@718e81b` + tes di atas): **identik dengan referensi Windows 0.8.7 di semua skenario**, termasuk
  `gabung-tanpa-audit-a` (`L=1`) dan penolakan schema 4 (`VaultTooNew`).
- Skrip keluar dengan kode 1 karena 6 masalah yang **semuanya di Android**: Android HEAD (1.1.1) kehilangan `db_meta_json`,
  `db_meta_updated_at`, `api_shared_at`, `missing_share_syncs`, `pending_removals`, dan `remove_requests`; Android HEAD dan
  working tree (1.1.2) belum menyimpan `audit_key` dari remote (`L=0`). Tidak ada tindakan di Linux.
- `api_store.rs` Linux masih identik dengan `goshell/core/src/api_store.rs`.
- Catatan menjalankan: work folder bawaan (`%TEMP%\goshell-kompat-vault`) berisi cache build `libsqlite3-sys` yang rusak
  (`bindgen.rs` tidak ditemukan); jalankan dengan `-DirKerja <folder baru>` bila terjadi.

### Diperbaiki — ekspor known_hosts & CSV audit memakai nama sementara tetap
- **Masalah (ditemukan saat Tahap 2):** `Vault::export_known_hosts_file` (`vault.rs`) dan ekspor CSV audit (`audit::write_csv`)
  menulis ke `<berkas>.tmp` (nama tetap, ekstensi diganti) dengan izin bawaan lalu rename. Dua penulisan bersamaan bisa saling
  menimpa berkas sementara, `ekspor.csv` dan `ekspor.txt` di folder yang sama memakai `ekspor.tmp` yang sama, berkas sementara
  tertinggal bila rename gagal, dan CSV audit (berisi target & detail kueri) dibuat 0644 di Linux.
- **Perbaikan:** helper baru `audit::write_private_atomic` dengan standar yang sama seperti penyimpanan vault: berkas sementara
  `.<nama>.<uuid>.tmp` di folder yang sama (`create_new`), izin **0600** di Unix sejak dibuat, `sync_all`, lalu rename; bila gagal,
  berkas sementara dihapus. Kedua ekspor memakai helper ini. Berkas tujuan yang sudah ada diganti seluruhnya, sehingga izinnya ikut
  menjadi 0600 (OpenSSH menerima `known_hosts` 0600).
- **Tes:** `audit::tests::tulis_atomik_privat` (isi diganti, nama dasar sama tidak bentrok, tanpa sisa `.tmp`, 0644 → 0600 di Unix,
  rename gagal tidak meninggalkan berkas sementara). `cargo test -p goshell-core --lib` 69/69 di Windows; `audit::` + `known_hosts`
  6/6 di WSL `goshell-ubuntu`.
- **Lintas platform:** core Windows (`goshell/core`) dan Android (`goshell-android/core`) masih memakai pola lama di `audit.rs`
  (ekspor CSV) dan `export_known_hosts_file`, dan **penyimpanan vault mereka sendiri** (`persist_with`/`persist`) juga masih menulis
  ke `vault.tmp` bernama tetap. Belum diubah di sana; bawa helper ini saat core disatukan (Tahap 4) atau lebih awal bila diminta.

---

## [0.8.3-linux] — 2026-12-07

Tag `v0.8.3-linux` menunjuk commit `065c935`; paket `dist-deb/GoShell_0.8.3_amd64.deb` + `SHA256SUMS-linux.txt` dibangun 2026-12-07.

### Catatan versi
- Commit `12d95a8` (2026-12-04) berjudul `feat(v0.8.4)`, tetapi **tidak ada rilis 0.8.4 untuk Linux**: commit itu dibuat sebelum
  versi dinaikkan ke 0.8.3, dan seluruh isinya termasuk dalam **0.8.3-linux**. Berkas versi (`package.json`, `Cargo.toml`,
  `tauri.conf.json`) memang 0.8.3.

### Ditambahkan sejak 0.8.2-linux
Ringkasan dari riwayat commit (rincian ada di pesan commit masing-masing):
- **SFTP antar server**, **Terminal Auto-Reconnect**, **Snippets per-server**, dan **rate-limit RevealGuard** (`12d95a8`).
- **Database Studio** bergaya TablePlus/DBeaver/Navicat (`d9e6613`), lalu impor koneksi DBeaver/DBX/TablePlus/Navicat,
  Saved Queries, Visual EXPLAIN, impor CSV/JSON, SQL Dump, DBML, dan Table Designer (`c6ed7c0`).
- Impor kunci **PEM/PKCS#8/PuTTY `.ppk`**, favorit & riwayat DB **terenkripsi di Vault**, tombol **Batal Kueri**,
  **auto-lock 15 menit**, dan pengaman snippet (`25290a1`).
- Halaman **Team** didesain ulang menjadi 5 tab seperti Windows, dan **konfirmasi konflik** sebelum menimpa berkas SFTP (`065c935`).
- Nama lengkap akun GoCloud di sidebar dan baris Ketua di daftar Anggota Team (`e9335b1`).

### Diperbaiki sejak 0.8.2-linux
- Parsing `forwards_list.rules` dan field epoch di halaman Team (`95eff31`).
- Kontras Mode Terang, dan kartu aset dari beberapa team digabung menjadi satu (`e965641`).

### Versi
- Versi dinaikkan **0.8.2 → 0.8.3** di `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`,
  `crates/goshell-core/Cargo.toml`, `Cargo.lock`, `src/App.svelte` (label versi di UI), `src/components/HelpModal.svelte`,
  `README.md`, dan `docs/ARSITEKTUR-LINUX.md`. Versi ini juga yang dibaca updater (`CARGO_PKG_VERSION`) dan dikirim di User-Agent.
- Paket: `dist-deb/GoShell_0.8.3_amd64.deb`.

### Diperbaiki — API Client: data Windows & Linux saling terhapus saat sinkron (penting)
- **Masalah:** API Client Linux ≤ 0.8.2 menulis field vault `api_store_json` dengan format sendiri
  (`collections[].requests[]`, `environments[].vars`, camelCase), sedangkan GoShell Windows (dan Android, yang hanya membaca)
  memakai format `Requests[]` / `Environments[].Variables` (PascalCase). Field ini disinkron *last-writer-wins* utuh, sehingga:
  - setelah Linux menyimpan, Windows & Android melihat API Client **kosong**, lalu begitu Windows menyimpan, seluruh data Linux tertimpa;
  - sebaliknya, setelah Windows menyimpan, Linux melihat daftar kosong dan penyimpanan berikutnya di Linux **menghapus** seluruh koleksi Windows
    (termasuk field yang tidak dikenal Linux: Assertions, Extractors, Form/Multipart, OAuth, Proxy, Timeout, dll.).
- **Perbaikan:**
  - **Format dijaga oleh core Rust** — modul baru `crates/goshell-core/src/api_store.rs` (`normalize`) dipanggil `Vault::api_store()`
    dan `Vault::set_api_store()`. Setiap baca & simpan, isi diubah ke **format kanonik lintas platform** (format Windows, PascalCase),
    struktur divalidasi (JSON rusak/struktur salah → `CoreError::Invalid`, isi lama tidak tertimpa), riwayat dipangkas ke 50,
    dan **properti yang tidak dikenal dipertahankan**. Data format lama yang masuk lewat sync dari perangkat lain juga dinormalkan saat dibaca.
  - **Migrasi otomatis** format lama Linux di core: koleksi, request (body `text` → `raw`, auth selain bearer/basic → `none`), header,
    environment (`secret` → `IsSecret`), riwayat (`at` → `TimestampMs`, plus `Snapshot`), dan environment aktif.
  - Berkas `api_store.rs` **identik** dengan `goshell/core/src/api_store.rs` (core Windows & Android). Selama kedua core belum disatukan,
    perubahan pada salah satunya wajib disalin ke yang lain (cek dengan `cmp`).
  - Frontend hanya memetakan format kanonik ↔ model UI di `src/lib/apiStore.ts` (`parseApiStore`, `serializeApiStore`);
    `ApiClientPage.svelte` hanya memakai fungsi tersebut. Field yang tidak dikenal UI Linux dipertahankan di `_raw` (akar, request,
    baris header/params, environment, variabel, riwayat) lalu ditulis ulang apa adanya.
  - Koleksi = nama `Collection` pada tiap request (sama seperti Windows). Ganti nama koleksi di Linux memperbarui semua request di dalamnya.
    Catatan: koleksi kosong yang baru dibuat hanya ada selama sesi sampai sebuah request disimpan ke dalamnya.
  - Nilai bawaan `api_store_load` di `src-tauri/src/api_client.rs` diganti ke format kanonik.
  - Riwayat kini menyimpan `Snapshot` request (body dipangkas > 8 KB seperti Windows), jadi entri riwayat membuka request lengkap
    (header, auth, body) — juga di GoShell Windows.
- **Penyesuaian perilaku agar sama dengan Windows:**
  - Tab baru **Params** (query parameter dengan centang aktif/nonaktif); URL dikirim dengan Params aktif digabung seperti `BuildUrl` Windows.
  - Auth **API Key** (header atau query). Request **OAuth 2.0** dari Windows dikirim memakai token tersimpannya (Bearer);
    pengambilan token baru tetap dilakukan di Windows.
  - Variabel GraphQL (`GraphqlVars`) bisa diisi dan ikut dikirim.
  - Body *Raw Text* mengirim `Content-Type: text/plain; charset=utf-8` bila belum diatur.
  - Variabel environment yang dinonaktifkan di Windows tidak lagi dipakai saat substitusi `{{var}}`.
  - Body `form`/`multipart` dari Windows ditampilkan sebagai info, isinya tetap utuh, tetapi belum bisa diedit/dikirim dari Linux
    (Linux menolak mengirim alih-alih mengirim tanpa body).
- **Tes:**
  - Rust: `cargo test -p goshell-core --lib api_store` — 6 tes normalisasi/migrasi + 1 tes vault (`api_store_selalu_format_kanonik`).
  - Frontend: `tests/api-store.test.mjs` (6 kasus: tulis ulang data Windows tanpa kehilangan field, ganti nama koleksi, input kosong/rusak,
    snapshot riwayat, `buildUrl` + API key query, normalisasi hasil impor Postman). `npm test` → 27/27 lolos.
- **Verifikasi (2026-12-06, WSL `goshell-ubuntu`):** `svelte-check` 0 error/0 peringatan, `vite build` sukses, `npm test` 27/27,
  build `.deb` `GoShell_0.8.3_amd64.deb`, terpasang & uji jalan di WSL (`scripts/wsl-test-deb-install.sh`).
- **Belum diverifikasi:** uji sinkron end-to-end Windows ↔ Linux.
- **Kompatibilitas:** core Windows memakai `api_store.rs` yang sama; aplikasi Windows mempertahankan properti tak dikenal
  (`Core/ApiStoreModel.cs`, `[JsonExtensionData]`). Android hanya membaca field ini dan tidak perlu diubah. Kontrak format dijelaskan di [docs/ARSITEKTUR-LINUX.md](docs/ARSITEKTUR-LINUX.md#5-format-data-api-client-lintas-platform).

### Diperbaiki — Skrip build `.deb` bisa menyalin paket versi lama
- **Masalah:** `scripts/wsl-build-deb.sh` memilih `.deb` dengan `ls -1 … | head -n 1`, yaitu berkas **pertama menurut abjad** di folder
  bundle (`~/.cache/goshell-linux-target/release/bundle/deb/`). Folder itu masih menyimpan `.deb` dari build sebelumnya, sehingga saat
  membangun 0.8.3 skrip justru menyalin `GoShell_0.8.2_amd64.deb` lama ke `dist-deb/` dan menulis checksum-nya (ditemukan 2026-12-06).
- **Perbaikan:** skrip menentukan versi yang dibangun (variabel opsional `GOSHELL_VERSION`, atau `version` di `src-tauri/tauri.conf.json`)
  dan hanya mengambil `*_<versi>_*.deb`; jika berkas versi itu tidak ada, skrip gagal dengan pesan jelas alih-alih menyalin paket lain.
- Bug yang sama ada di `scripts/wsl-test-deb-install.sh` (memasang `.deb` pertama menurut abjad di `dist-deb/`, sehingga 0.8.2 terpasang
  ulang meski 0.8.3 tersedia). Kini skrip memasang **versi tertinggi** (`sort -V`), atau berkas yang diberikan sebagai argumen pertama.
- **Baru:** `GOSHELL_VERSION=x.y.z bash scripts/wsl-build-deb.sh` membangun paket dengan versi tersebut (`tauri build --config`)
  tanpa mengubah berkas versi proyek — untuk build uji.

---

## [0.8.2-linux] — 2026-12-02

Rilis perdana **GoShell untuk Linux (Debian & Ubuntu `amd64`)** dengan paritas fitur penuh terhadap **GoShell Windows `v0.8.2`** dan kompatibilitas penuh `VAULT_SCHEMA = 3` (Windows ↔ Linux ↔ Android).

### Tahap 1 — Fondasi Linux Native & Kamus CLI
- **Core & Vault (`goshell-core`):** Argon2id + XChaCha20-Poly1305 (`VAULT_SCHEMA = 3`), rotasi cadangan `.bak1`–`.bak5`, izin POSIX `0600`/`0700`, audit log berantai hash.
- **SSH & Terminal Linux:** Engine `russh` murni, shell lokal POSIX PTY (`bash`/`zsh`/`sh`/`$SHELL`), Serial Linux (`/dev/ttyUSB*`, `/dev/ttyACM*`, `/dev/ttyS*`), Telnet, X11 auto-detect `xauth`, SudoGuard tahan UTF-8, clipboard native Linux (`wl-copy`/`wl-paste`/`xclip`/`xsel`) untuk *copy-on-select* & klik-kanan paste.
- **SFTP & Transfer:** Browser dua panel, antrean transfer *resumable* terenkripsi, `chmod`, serta Editor Teks SFTP bawaan (`<= 1 MiB`).
- **Database Workspace Multi-Tab:** 8 engine (`PostgreSQL`, `MySQL`, `MariaDB`, `SQL Server`, `SQLite`, `Redis`, `MongoDB`, `ClickHouse`) murni `rustls` tanpa `libssl` sistem, pohon `DATABASE` & `SISTEM` ala phpMyAdmin/GoShell Windows, tunnel SSH.
- **Cloud Sync & OAuth:** GoCloud / Nextcloud Login Flow v2 dan Google Drive OAuth Desktop PKCE bawaan dengan halaman callback bertema gelap GoShell.
- **Panel Samping Terminal & Kamus CLI:** 3 tab cepat (**Snippets** `Ctrl+Shift+S`, **Riwayat Sesi** `Ctrl+Shift+H`, **Kamus CLI 90+ entri** `Ctrl+Shift+K`).

### Tahap 2 — Produktivitas, API Client, Keamanan UX & Kolaborasi Team
- **Impor `~/.ssh/config`:** parser konfigurasi SSH standar maupun berkas kustom.
- **Snippets Dinamis:** dukungan parameter `{{nama}}` dan `{{nama=bawaan}}` dengan modal isian sebelum eksekusi.
- **5 Tema Terminal & Zoom Font:** `dark`, `light`, `neon`, `high-contrast`, `hacker` + `Ctrl +` / `Ctrl -` / `Ctrl 0`.
- **Keamanan UX:** **Auto-Lock Idle** (`0/5/15/30/60` menit) dan **Lihat & Salin Password** (Host SSH & Database) dengan verifikasi Master Password + auto-hide 60 detik.
- **API Client Tersinkron Vault v3:** Collections, Environments (`{{var}}` + variabel dinamis), History, Headers/Auth/Body (JSON/GraphQL/Text), dan Impor Postman v2.1 JSON.
- **Peningkatan Database Workspace:** Impor URI / `.env`, Run Selected SQL, Destructive SQL Guard (`DROP`/`TRUNCATE`/`DELETE` atau `UPDATE` tanpa `WHERE`), sort header kolom, filter hasil, ekspor Markdown & TSV.
- **Kolaborasi Team E2E Lengkap:** dukungan seluruh **5 jenis aset** (Host SSH, Database, SSH Key, Snippet, Port Forward), modal **Tambah Aset Sekaligus**, pencarian & filter aset, serta pintasan **Bagikan ke Team** langsung dari kartu Host & Database.
- **Detektor VPN Linux & Panduan Interaktif:** pantauan antarmuka VPN `/sys/class/net` dan panduan interaktif 8 bab (`?`).

### Tahap 3 — Polish & Kesiapan Rilis Produksi
- **Broadcast Command & Split-Pane:** bar perintah cepat inline pada Mode Broadcast + penerusan otomatis Snippets, Riwayat Sesi, dan Kamus CLI ke seluruh tab target Broadcast.
- **Auto-Sync Cloud & Team:** sinkronisasi terjadwal kini mencakup `team_sync_all`, ditambah sinkronisasi Team otomatis di latar belakang setiap kali aset Team diubah.
- **Ekspor Database Lanjutan:** dukungan salin **JSON**, **SQL `INSERT`**, dan klik-ganda salin isi sel.
- **Pengujian & Paket Portabel:** tambahan 6 unit test utilitas (`npm test` 11/11 lulus), skrip build AppImage (`scripts/wsl-build-appimage.sh`), dan daftar uji rilis bare-metal Debian/Ubuntu.
