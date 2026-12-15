# Rencana GoShell untuk macOS

Status: **dikerjakan bertahap di branch `macos`** (mulai 2026-12-13).

Keputusan:
- Basis kode = GoShell Linux (Tauri 2 + Svelte 5 + Rust), branch **`macos`** dicabang dari `linux`.
- Semua fitur dibangun dulu secara bertahap; **`.dmg` dibuat di akhir** (final).
- Uji di Mac pinjaman. Selama pengembangan tidak ada Mac, jadi kode macOS diperiksa dengan kompilasi silang
  (`scripts/wsl-check-macos.sh mac` di WSL) dan tes Linux harus tetap lolos.
- Sinkron cloud GoCloud/Nextcloud dan Google Drive (Google Drive diaktifkan 2026-12-15; OAuth bawaan disuntik `mac-build.sh`).
- macOS minimum **12 (Monterey)**. **Tanpa akun Apple Developer**: tanda tangan ad-hoc, tanpa notarisasi.

## Status pengerjaan (2026-12-13)

Sudah di branch `macos`:

| Bagian | Berkas | Keterangan |
|---|---|---|
| Dependensi & bundle | `src-tauri/Cargo.toml`, `src-tauri/tauri.macos.conf.json`, `src-tauri/Info.plist`, `src-tauri/icons/icon.icns` | Target `app`+`dmg`, macOS 12+, ad-hoc, izin Jaringan Lokal |
| Shell lokal | `local.rs` | PTY dibuka untuk `cfg(unix)`; zsh bawaan di macOS |
| Serial | `serial.rs` | `cfg(unix)`; macOS hanya `/dev/cu.*`, port sistem disembunyikan |
| Clipboard, tautan, VPN | `api.rs` | `pbcopy`/`pbpaste` (UTF-8), `open`, `getifaddrs` (utun/ipsec/ppp ber-IPv4) |
| Keychain & Touch ID | `keystore.rs` (baru), `cloud.rs`, `hello.rs` | Linux tetap `secret-tool`/`pkcheck` dengan atribut yang sama |
| Pembaruan | `updater.rs` | Payload `macos-universal` `.app.tar.gz`, tukar bundle atomik, fallback manual |
| Rilis | `scripts/mac-build.sh`, `scripts/rilis-macos.mjs`, `scripts/landing-macos.html`, `tests/rilis-macos.test.mjs` | Build di Mac, tanda tangan di mesin pemegang kunci |
| UI | `src/lib/platform.ts` (baru), `App.svelte`, `TerminalPane.svelte`, komponen lain | Pintasan ⌘, Option = Meta di terminal, ⌘0 di terminal = reset zoom |
| Agen AI | `agent/proctree.rs`, `agent/launcher.rs`, `agent/bridge.rs`, `agent/glue.rs`, `main.rs`, `sessions.rs`, `state.rs`, `scripts/mac-build.sh` | Gerbang modul `cfg(unix)`; induk proses dari `proc_pidinfo`, nama dari `proc_name`, identitas klien `getpeereid` + `LOCAL_PEEREPID` (lewat tokio); PATH login shell; `LANG` UTF-8 untuk PTY; `goshell-bridge` universal di `Contents/MacOS/` |
| Teks platform | `HelpModal.svelte`, `HelloControl.svelte`, `ConnectionsPage.svelte`, `SftpPage.svelte`, `ApiClientPage.svelte` | Panduan, Keychain/Touch ID, serial `/dev/cu.*` (termasuk pola validasi form), font cadangan Menlo |
| Kamus CLI | `cli_dict.rs`, `CliDictionary.svelte` | Kategori "macOS & Homebrew" (24 entri) hanya di build macOS |
| Menu bar | `macmenu.rs` (baru), `main.rs`, `App.svelte`, `UpdaterPanel.svelte` | Menu Indonesia: GoShell (Tentang, Pengaturan… ⌘,, Periksa Pembaruan…, Sembunyikan, Keluar), Berkas (Shell Lokal Baru, Kunci Vault), Edit, Tampilan (Layar Penuh), Jendela, Bantuan (Panduan). Tanpa "Tutup Jendela" ⌘W agar sesi tidak tertutup |
| Jendela & Dock | `main.rs`, `macmenu.rs`, `HelpModal.svelte` | Tombol tutup menyembunyikan jendela (sesi tetap jalan), klik Dock/instans kedua/item menu memunculkan lagi, ⌘Q menutup semua sesi lewat `RunEvent::Exit` |
| Google Drive | `AccountPage.svelte`, `HelpModal.svelte`, `google.rs`, `scripts/mac-build.sh` | Panel Google Drive tampil di macOS; halaman callback OAuth bertanda MACOS; OAuth Desktop bawaan disuntik saat build dari `goshell-google-oauth.env` (di luar repo) |
| Skrinsut (tahap 4) | dari branch linux (`64a3c25` core `.gsshot`, `fb0c754` UI/galeri/laporan/MCP) + `macsnap.rs` (baru), `screenshots/snap.rs`, `Cargo.toml` | Potret lewat `WKWebView takeSnapshotWithConfiguration` (tanpa izin Screen Recording), salin gambar lewat `NSPasteboard` (`public.png`), pintasan ⌘⇧S / ⌘⇧⌥S (Snippets pindah ke ⌘⇧P), laporan dibuka dengan `open` |
| Kunci saat layar dikunci | `macscreen.rs` (baru), `main.rs`, `Cargo.toml` (fitur objc2-foundation), `App.svelte`, `types.ts`, `HelpModal.svelte` | Notifikasi `com.apple.screenIsLocked` → event `os-screen-locked` → vault dikunci bila preferensi "Kunci saat layar Mac dikunci" aktif (bawaan: aktif) |
| X11 forwarding | `goshell-core/forwarding_client.rs`, `config.rs`, `X11Settings.svelte` | X server lokal lewat socket Unix `/tmp/.X11-unix/X<n>` lalu TCP (Linux ikut diuntungkan: Xorg/Xwayland bawaan tidak membuka TCP); XQuartz: socket launchd dari `$DISPLAY` (`/private/tmp/com.apple.launchd.…/org.xquartz:0`, menyalakan XQuartz otomatis) dicoba lebih dulu, `/opt/X11/bin/xauth`, display dari socket bila `$DISPLAY` tidak diwarisi |

Terverifikasi: `svelte-check` 0 galat, `npm test` 34 lulus, `cargo test -p goshell` (Linux, termasuk uji ujung ke ujung `goshell-bridge`) 72 lulus tanpa peringatan,
dan `scripts/wsl-check-macos.sh mac` (`cargo-zigbuild check --all-targets` untuk `aarch64-apple-darwin` dan
`x86_64-apple-darwin`, Zig 0.17.1) lolos tanpa galat maupun peringatan. Pemeriksaan ini tidak melakukan link dan tidak
menjalankan apa pun: perilaku di macOS (Keychain, Touch ID, PTY, pembaruan, `.dmg`) baru teruji di Mac pinjaman.

Semua fitur sudah diport. Tahap berikutnya: build `.dmg` di Mac pinjaman (`scripts/mac-build.sh`) dan jalankan
daftar uji §5.1.

---

## 1. Prinsip

1. **Kode macOS dipisah dengan `cfg`, bukan menyalin berkas.** Pembeda `#[cfg(target_os = "macos")]`; kode yang berlaku
   untuk Linux dan macOS memakai `cfg(unix)`. Perubahan di `linux` di-merge berkala ke `macos` agar tidak menyimpang.
2. **Core tetap `crates/goshell-core`.** Format vault, Team, dan sinkronisasi otomatis sama dengan Linux, sehingga tidak ada
   core keempat yang harus dijaga kompatibilitasnya. Aturan `VAULT_SCHEMA` tetap berlaku untuk tiga core yang ada.
3. **Build Linux tidak boleh berubah perilakunya.** Setiap perubahan untuk macOS harus tetap lolos `cargo test` dan
   `wsl-build-deb.sh` di Linux.
4. **Kunci rilis tidak pernah masuk CI.** CI hanya membangun dan menguji. Manifest pembaruan ditandatangani secara lokal,
   sama seperti di Linux.

## 2. Jalur build tanpa Mac

GitLab `gitlab.gorontaloprov.go.id` tidak punya runner macOS. Build `.app`/`.dmg` (`hdiutil`, `codesign`, SDK Apple)
hanya bisa dilakukan di macOS. Pilihannya:

| Opsi | Cara | Kelebihan | Kekurangan |
|---|---|---|---|
| **A. GitHub Actions (disarankan)** | Mirror branch `linux` ke repo GitHub **privat**, runner `macos-latest` (Apple Silicon) | Murah, bisa diulang, log dan artefak tersimpan, runner punya sesi GUI untuk uji asap | Kode keluar dari GitLab pemerintah. Kuota menit macOS di repo privat terbatas (dihitung lebih mahal dari Linux) |
| B. Sewa Mac awan (Scaleway Mac mini, MacinCloud, dll.) | Build dan uji manual lewat VNC/SSH | Bisa uji interaktif seperti Mac sungguhan | Berbayar per hari/bulan, build manual |
| C. Cross-compile dari Linux (osxcross) | SDK Apple diekstrak ke Linux | Tanpa layanan luar | Lisensi SDK Apple hanya untuk perangkat Apple, rapuh, tetap tidak bisa diuji. **Tidak disarankan** |

Saran: **A untuk build dan uji otomatis**, lalu **B sesekali** (sewa 1 hari) untuk uji manual sebelum rilis pertama.

Rahasia build di CI:
- `GOSHELL_UPDATE_URL` bukan rahasia, cukup disimpan sebagai variabel workflow.
- `GOSHELL_GOOGLE_CLIENT_ID/SECRET` (`option_env!` di `google.rs`): diputuskan 2026-12-15 Google Drive aktif di macOS.
  `scripts/mac-build.sh` membacanya dari `goshell-google-oauth.env` di folder induk repo (atau `GOSHELL_OAUTH_ENV`),
  berkas di luar repo yang dibawa sendiri ke Mac; bila build lewat CI, simpan sebagai variabel tersamar.
- Kunci rilis Ed25519 **tidak** diunggah. Artefak CI diunduh, diperiksa SHA-256-nya, lalu manifest ditandatangani lokal.

## 3. Pemetaan kode khusus Linux → macOS

| Area | Berkas | Linux sekarang | macOS | Fase |
|---|---|---|---|---|
| Dependensi | `src-tauri/Cargo.toml` | `rfd` (gtk3), `libc`, `serialport` hanya untuk `linux` | Tambah blok `cfg(target_os = "macos")`: `rfd` (default macOS), `libc`, `serialport`, `security-framework`, `objc2-local-authentication` | 1 |
| Bundle | `tauri.conf.json` | target `deb` | Target `dmg` + `app`, `bundle.macOS` (`minimumSystemVersion` 12.0, `signingIdentity: "-"` = ad-hoc), ikon `.icns`, build `universal-apple-darwin` | 1 |
| Shell lokal | `local.rs` | `linux_pty` (`openpty`, `setsid`, `SIGHUP`) | `openpty` juga ada di macOS, jadi modul dibuka untuk `cfg(unix)` dengan penyesuaian header `libc` (mis. `TIOCSCTTY`). Shell bawaan `$SHELL` (zsh) sebagai *login shell* agar PATH Homebrew terbaca | 2 |
| Serial | `serial.rs` | `TTYPort`, perangkat `/dev/ttyUSB*` | `serialport` mendukung macOS, jadi dibuka untuk `cfg(unix)`. Daftar perangkat `/dev/cu.*` | 2 |
| Clipboard | `api.rs` `clipboard_write/read` | `wl-copy` / `xclip` / `xsel` | `pbcopy` / `pbpaste` (selalu ada di macOS) | 2 |
| Buka tautan/folder | `api.rs` `open_external`, `updater.rs` | `xdg-open` | `open` | 2 |
| Detektor VPN | `api.rs` `vpn_status` | `/sys/class/net` | `getifaddrs`: `utun*`, `ipsec*`, `ppp*`. macOS selalu punya beberapa `utun` milik sistem (iCloud, Private Relay), jadi hanya dihitung bila punya alamat IPv4 atau rute default | 2 |
| Token cloud | `cloud.rs` | `secret-tool` (Secret Service) | Keychain (`security-framework`, item generik layanan `id.my.elkhair.goshell`) | 2 |
| Buka cepat | `hello.rs` | gerbang `pkcheck` (polkit) + kunci di `secret-tool` | Gerbang **LocalAuthentication** (Touch ID / sandi akun Mac) + kunci di Keychain. Polanya sama dengan Linux: gerbang lunak + penyimpanan rahasia OS | 2 |
| Pintasan & menu | frontend Svelte, `main.rs` | Ctrl | Pintasan aplikasi memakai **Cmd** (Cmd+C/V salin-tempel, Cmd+= zoom, Cmd+Shift+S/H/K panel). **Ctrl tetap untuk terminal** (Ctrl+C = SIGINT). Menu bar native (App, Edit, Window), karena tanpa menu Edit Cmd+C/V/Q tidak berfungsi di WKWebView | 2 |
| Pembaruan otomatis | `updater.rs` | Unduh `.deb`, validasi header ar, pasang lewat `pkexec apt-get` | Payload `macos-universal` berupa `.app.tar.gz`. Validasi Ed25519 + SHA-256 sama dengan Linux. Pemasangan = ekstrak ke folder sementara, ganti `GoShell.app` di lokasi saat ini, jalankan ulang | 3 |
| Agen AI | `agent/` (`proctree.rs`, `launcher.rs`, `bridge.rs`) | `SO_PEERCRED` + `/proc/<pid>/stat` + `/proc/<pid>/comm` | `getpeereid` + `LOCAL_PEEREPID` (keduanya dari `peer_cred` tokio) + `proc_pidinfo(PROC_PIDTBSDINFO)` + `proc_name` (selesai) | 5 |
| Kamus CLI | `cli_dict.rs` | Bagian Debian/Ubuntu | Kategori "macOS & Homebrew" (selesai) | 4 |
| Deteksi WSL | `main.rs`, `api.rs`, `hello.rs` | Sudah di bawah `cfg(linux)` | Tidak perlu diubah | — |

Folder data otomatis menjadi `~/Library/Application Support/id.my.elkhair.goshell` (lewat `app_data_dir`). `GOSHELL_DATA_DIR`
tetap berlaku.

## 4. Fase kerja

### Fase 0 — Infrastruktur build
- **Sudah:** job GitLab `macos:cross-check` (`.gitlab-ci.yml`) di branch `macos`: Zig 0.17.1 (SHA-256 dipatok) +
  cargo-zigbuild 0.25.0, `cargo-zigbuild check --locked` untuk aarch64/x86_64-apple-darwin atas `goshell-core`, `goshell`,
  `goshell-bridge` (semua target termasuk tes). Job Linux (core, frontend, tauri) ikut berjalan di branch ini.
- **Sudah (2026-12-15):** cermin GitHub privat `github.com/khairull/GoShell` (remote `github`, semua branch & tag) dan
  workflow `.github/workflows/macos.yml` di runner `macos-14`: `scripts/mac-build.sh` (tes Rust/UI + DMG universal),
  uji buka 20 detik + tangkapan layar, artefak `dist-mac/` 30 hari. Secret opsional `GOSHELL_GOOGLE_CLIENT_ID/SECRET`.
  Repo utama tetap GitLab; push ke `macos` dikirim ke kedua remote.
- Keputusan §7 diambil.
- Repo GitHub privat + mirror branch `linux` (push dari lokal, atau mirror otomatis GitLab → GitHub).
- Workflow `.github/workflows/macos.yml`: `cargo test` (core + `src-tauri`), `npm ci && npm run build`,
  `tauri build --target universal-apple-darwin --bundles app,dmg`. Artefak `.dmg`, `.app.tar.gz`, `SHA256SUMS`.

### Fase 1 — Build pertama yang bisa dibuka
- Blok dependensi macOS, konfigurasi bundle, ikon `.icns`, tanda tangan ad-hoc.
- Fitur yang belum diport menampilkan pesan "belum tersedia di macOS" (pola `cfg(not(linux))` yang sudah ada), tidak crash.
- **Selesai bila:** CI menghasilkan `.dmg` universal, aplikasi terbuka di runner (tangkapan layar `screencapture`), dan vault
  baru bisa dibuat serta dibuka.

### Fase 2 — Padanan platform
- Semua baris Fase 2 di §3: shell lokal, serial, clipboard, `open`, VPN, Keychain, Touch ID, pintasan Cmd, menu bar.
- Tes unit `local.rs` dan `hello.rs` dibuka untuk macOS (sekarang `cfg(all(test, linux))`).
- **Selesai bila:** SSH, SFTP, DB, API Client, Team, sinkron Nextcloud, shell lokal, dan buka cepat lolos uji di runner,
  dan vault yang dibuat di macOS terbaca oleh Linux/Windows/Android (`compat_vault`).

### Fase 3 — Rilis dan pembaruan
- `updater.rs`: payload macOS + pemasangan `.app`.
- `scripts/rilis-macos.mjs` (mengikuti `rilis-linux.mjs`): unduh artefak CI → periksa SHA-256 → tulis dan tandatangani
  `latest-macos.json` → unggah ke `goshell.elkhair.my.id/mac/` (cPanel DomaiNesia) → halaman unduhan dari `landing-linux.html`.
- Halaman unduhan memuat panduan pembukaan pertama (lihat §6).
- **Selesai bila:** versi N terpasang dari `.dmg` dan berhasil memperbarui diri ke versi N+1.

### Fase 4 — Uji manual dan rilis pertama
- Sewa Mac awan 1 hari: jalankan daftar uji (instal dari `.dmg`, buka pertama, semua menu, Touch ID bila ada, pembaruan,
  hapus aplikasi). Hasil dicatat di `CHANGELOG.md`.
- Rilis `v0.x.y-macos` (versi sama dengan Linux).

### Fase 5 — Agen AI di macOS (selesai, belum diuji di Mac)
- Modul agen dibuka untuk `cfg(unix)`. Pemeriksa turunan proses memakai fungsi baca-proses per OS, jadi logika rantai
  induk + waktu mulai (tolak PID induk yang dipakai ulang) sama persis dengan Linux.
- `proctree.rs`: `proc_pidinfo(PROC_PIDTBSDINFO)` → PID induk + waktu mulai (mikrodetik), `proc_name` → nama proses
  (cek entri MCP Antigravity milik jendela GoShell yang masih hidup).
- Identitas klien bridge: `peer_cred` tokio di macOS memakai `getpeereid` (UID) + `LOCAL_PEEREPID` (PID), jadi
  `bridge.rs` tidak berubah. Folder socket: `$TMPDIR/goshell-<uid>` (per pengguna), atau `/tmp/goshell-<uid>` bila path
  melewati batas `sun_path` 104 byte.
- `launcher.rs`: PATH dibaca sekali dari `$SHELL -l -c` (batas 3 detik, dibungkus penanda agar teks dari profil
  diabaikan), digabung PATH proses + `/opt/homebrew/bin` + `/usr/local/bin`, dipakai untuk mencari dan menjalankan CLI
  agen. Dibaca di latar saat aplikasi mulai.
- `local.rs`: `LANG=en_US.UTF-8` bila aplikasi dibuka dari Finder tanpa locale (berlaku juga untuk shell lokal).
- `scripts/mac-build.sh`: `goshell-bridge` dibangun untuk kedua arsitektur, digabung `lipo`, dipaket sebagai
  `externalBin` (`Contents/MacOS/goshell-bridge`) sehingga ikut ditandatangani ad-hoc bersama bundle.

### Fase 6 — Opsional: akun Apple Developer
- Tanda tangan Developer ID + notarisasi, sehingga peringatan Gatekeeper hilang.
- Keychain berbasis *team ID*, sehingga prompt "izinkan akses Keychain" sesudah pembaruan hilang (lihat §6).

## 5. Pengujian tanpa Mac

| Lapisan | Di mana |
|---|---|
| `cargo test -p goshell-core` + `compat_vault` | Runner macOS (GitHub Actions) |
| `cargo test` `src-tauri` (PTY lokal, updater, Keychain, VPN parser) | Runner macOS |
| UI Playwright (`tests/ui`) | Linux/CI yang ada (tidak bergantung platform) |
| Uji asap aplikasi: jalankan `.app`, `screencapture`, unggah gambar sebagai artefak | Runner macOS (punya sesi GUI) |
| SSH sungguhan | `tests/support/sshd.rs` memakai sshd lokal, yang tersedia di runner macOS |
| Uji manual menyeluruh | Mac sewaan (Fase 4) |

Batasan: Touch ID tidak bisa diuji di runner (tidak ada sensor), sehingga hanya jalur fallback sandi akun yang teruji.
`tauri-driver` (WebDriver) tidak mendukung macOS, jadi uji UI end-to-end di aplikasi asli hanya bisa lewat tangkapan layar.

### 5.1 Daftar uji di Mac pinjaman

1. `scripts/mac-build.sh` selesai tanpa galat (tes Rust macOS termasuk uji ujung ke ujung `goshell-bridge`).
2. Pasang dari `.dmg`, buka pertama lewat *Privasi & Keamanan → Tetap Buka*.
3. Vault baru, SSH, SFTP, DB, shell lokal (zsh, karakter UTF-8 tampil benar), ⌘C/⌘V, ⌘F, ⌘+/⌘−/⌘0.
   Menu bar: ⌘, membuka Pengaturan, Periksa Pembaruan…, Panduan, Kunci Vault; ⌘V di terminal menempel sekali saja;
   ⌘W di halaman terminal menutup tab, bukan jendela.
   Tombol tutup merah saat sesi SSH aktif → jendela hilang, klik Dock → jendela & sesi kembali; ⌘Q → aplikasi keluar
   dan entri MCP Antigravity (bila ada tab agen) dicabut.
   ⌃⌘Q (kunci layar) saat vault terbuka → setelah login lagi GoShell meminta Master Password/Touch ID; matikan
   "Kunci saat layar Mac dikunci" di Pengaturan → vault tetap terbuka. Ulangi dengan menutup tutup MacBook.
4. Pengaturan → buka cepat: aktifkan, kunci vault, buka dengan Touch ID/password Mac.
5. Sinkron Nextcloud (token tersimpan di Keychain, tetap ada setelah aplikasi dibuka ulang).
6. Serial `/dev/cu.*` bila ada adaptor USB-serial.
7. Agen AI: buka tab Claude Code/Codex/Antigravity (CLI terpasang lewat Homebrew/npm, aplikasi dibuka dari Dock),
   jalankan satu perintah dengan persetujuan. Periksa `goshell-bridge` tidak diblokir Gatekeeper; bila diblokir, catat
   dan coba `xattr -dr com.apple.quarantine /Applications/GoShell.app`.
8. Pengaman agen: jalankan `goshell-bridge` dari Terminal.app dengan token dari tab agen → harus ditolak.
9. Pembaruan otomatis dari versi N ke N+1 (`.app.tar.gz`).
10. X11: pasang XQuartz, buka host dengan X11 forwarding aktif, jalankan `xeyes`/`xclock` di server. Periksa
    dua jalur: (a) XQuartz belum berjalan, GoShell dibuka dari Dock → `xclock` menyalakan XQuartz lewat socket launchd;
    (b) XQuartz sudah berjalan → tetap tampil. Bila (a) gagal, catat `echo $DISPLAY` dan `ls -l /tmp/.X11-unix` di Mac.
11. Skrinsut: ⌘⇧S di halaman Hosts (tampilan), di terminal (gambar + teks tersaring), ⌘⇧⌥S (seluruh jendela) → tidak ada
    dialog izin Screen Recording; galeri Logs → Skrinsut: buka, samarkan/potong, salin (tempel di Pratinjau/Notes),
    ekspor PNG, laporan sederhana → macOS meminta izin folder Dokumen sekali (teks dari `NSDocumentsFolderUsageDescription`), lalu
    Finder membuka ~/Documents/GoShell/Laporan/…; gambar tajam di layar Retina.
12. Google Drive: build dengan `goshell-google-oauth.env` di folder induk repo (log build: "OAuth Desktop Google bawaan …
    aktif"); Akun → Google Drive → Hubungkan → Safari/Chrome terbuka, login, halaman "Login Google Berhasil" (tag MACOS)
    → sinkron; vault yang sama terbaca dari GoShell Windows/Linux/Android lewat Google Drive.

## 6. Konsekuensi tanpa akun Apple Developer

- **Buka pertama:** macOS memblokir aplikasi yang tidak dinotarisasi. Sejak macOS 15, klik-kanan → Buka tidak lagi cukup.
  Pengguna harus membuka *Pengaturan Sistem → Privasi & Keamanan → Tetap Buka*, atau menjalankan
  `xattr -dr com.apple.quarantine /Applications/GoShell.app`. Langkah ini ditulis di halaman unduhan.
- **Tanda tangan ad-hoc wajib** untuk Apple Silicon. Tanpa tanda tangan sama sekali, macOS menyebut aplikasi "rusak".
- **Pembaruan otomatis tidak memicu Gatekeeper lagi**, karena berkas yang diunduh `reqwest` tidak diberi atribut karantina.
- **Keychain:** izin akses terikat pada tanda tangan aplikasi, dan tanda tangan ad-hoc berubah tiap build. Sesudah setiap
  pembaruan macOS akan bertanya sekali "GoShell ingin memakai Keychain". Cukup pilih *Selalu Izinkan*.

## 7. Keputusan teknis bawaan

- Kunci rilis: memakai kunci rilis Linux yang sama (`release-public-key.pub` sudah tertanam di build); manifest terpisah
  `latest-macos.json`.
- Build `.dmg` final: di Mac pinjaman (`npm ci && npx tauri build --target universal-apple-darwin`), atau GitHub Actions
  bila nanti dibutuhkan. CI GitLab hanya cek kompilasi silang (`macos:cross-check`), tidak membuat `.dmg`.
- Fase 6 (Apple Developer) tidak dikerjakan.
