# GoShell untuk Linux (Debian & Ubuntu)

**GoShell** (`id.my.elkhair.goshell` · `v0.8.8-linux`) adalah klien desktop **SSH, SFTP, Database, API Client, dan Kolaborasi Team E2E** untuk distribusi Linux berbasis **Debian** dan **Ubuntu**, dibangun di atas **Rust**, **Tauri 2**, **Svelte 5**, dan **`@xterm/xterm` 6**.

Paket `.deb` dibangun di atas **Ubuntu 22.04 LTS (`glibc 2.35`)** tanpa ketergantungan OpenSSL sistem (`libssl`), sehingga satu berkas installer kompatibel lintas:
- **Ubuntu** 22.04 LTS, 24.04 LTS, 26.04 LTS
- **Debian** 12 (Bookworm), Debian 13 (Trixie)
- **Linux Mint** 21 / 22, **Pop!_OS** 22.04 / 24.04, **Kali Linux**, serta turunan Debian/Ubuntu `amd64` lainnya
- Distro non-Debian (Fedora, Arch, openSUSE) melalui paket portabel **AppImage** (`scripts/wsl-build-appimage.sh`)

> Lihat [CHANGELOG.md](CHANGELOG.md) untuk catatan rilis lengkap dan [docs/ARSITEKTUR-LINUX.md](docs/ARSITEKTUR-LINUX.md) untuk rincian arsitektur teknis & keamanan.

---

## Ringkasan Fitur Utama

### 1. Vault Terenkripsi & Keamanan (`VAULT_SCHEMA = 4`, fase A)
- Enkripsi **Argon2id + XChaCha20-Poly1305** dengan rotasi cadangan otomatis `.bak1`–`.bak5` dan izin berkas ketat POSIX (`0600` berkas / `0700` direktori).
- Kompatibel penuh dengan **GoShell Windows (`v0.8.2`)** dan **GoShell Android (`v1.1.1`)** melalui **GoCloud / Nextcloud** (Login Flow v2) maupun **Google Drive** (`appDataFolder` OAuth Desktop PKCE).
- **Auto-Lock Idle** (`0 / 5 / 15 / 30 / 60` menit) di Pengaturan.
- **Lihat & Salin Password** (Host SSH dan Database) dengan verifikasi **Master Password Vault** dan otomatis disembunyikan setelah **60 detik**.
- **SudoGuard**: pengisian/konfirmasi `[sudo] password` (termasuk sudo-rs `[sudo: authenticate]` di Ubuntu 25.10+) yang sah dengan deteksi sesi bersarang, tahan karakter UTF-8, dan pencegahan spoofing prompt.
- **Audit Log berantai hash** dan verifikasi ketat fingerprint host (`known_hosts`).

### 2. Terminal SSH Murni (`russh`) & Shell Lokal Linux (POSIX PTY)
- Mesin SSH murni di Rust (`russh` + `russh-sftp`) — tanpa memanggil `/usr/bin/ssh` eksternal atau `SSH_ASKPASS`.
- Autentikasi **Password**, **SSH Key** (Ed25519/RSA/ECDSA), **Keyboard-Interactive (2FA/OTP)**, **SSH Agent** (`$SSH_AUTH_SOCK`), **Jump Host (Bastion)**, dan **Proxy SOCKS5 / HTTP CONNECT**.
- Shell lokal POSIX PTY (`$SHELL`, `bash`, `zsh`, `sh`) via `openpty` + `TIOCSWINSZ`.
- **5 Tema Terminal** (`dark`, `light`, `neon`, `high-contrast`, `hacker`), zoom font cepat (`Ctrl +` / `Ctrl -` / `Ctrl 0`), **Split hingga 4 panel**, serta **Mode Broadcast** multi-server dengan bar perintah cepat inline.
- Salin otomatis saat blok teks (*copy-on-select*) dan tempel klik-kanan native Linux (`wl-copy`/`wl-paste`, `xclip`, `xsel`).
- **Sorot Otomatis Output (`ccze`-style)** yang otomatis nonaktif di layar alternatif (`nano`, `vim`, `htop`), serta rekaman sesi terenkripsi (`.gsr`).
- **Impor `~/.ssh/config`** (otomatis atau berkas kustom) dan **Detektor VPN Linux** (`/sys/class/net`: `tun*`, `wg*`, `ppp*`, `tailscale*`, `zt*`, dll.).

### 3. Produktivitas Terminal & Kamus CLI
- Panel samping 3 tab yang bisa dibuka langsung di samping terminal:
  - **Snippets (`Ctrl+Shift+P`)** — mendukung parameter dinamis `{{nama}}` dan `{{nama=bawaan}}`.
  - **Riwayat Perintah Sesi (`Ctrl+Shift+H`)** — klik untuk kirim ulang ke terminal.
  - **Kamus CLI & Shortcut (`Ctrl+Shift+K`)** — 90+ referensi berbahasa Indonesia (Nano, Vim, Bash, Debian/Ubuntu, Systemd, Jaringan, Docker, Database, CSIRT), favorit, entri kustom, dan pengiriman urutan tombol mentah.
- **Panduan Interaktif (8 Bab)** dengan pencarian cepat melalui tombol `?`.
- **Skrinsut terenkripsi (`Ctrl+Shift+S`)** — potret terminal aktif, tampilan, atau seluruh jendela GoShell ke berkas `.gsshot` (kunci vault, format sama dengan Windows/Android). Galeri dengan catatan, samarkan, potong, salin, ekspor PNG, dan **laporan** (Pekerjaan/Insiden/Perubahan/Bebas) yang disusun sendiri atau oleh Agen AI.

### 4. SFTP Dua Panel, Transfer Resumable & Editor Teks
- Penjelajah berkas lokal ↔ remote dua panel, unggah/unduh dengan antrean terenkripsi yang dapat dijeda & dilanjutkan (*resumable*).
- Pengaturan izin oktal (`chmod`), rename/hapus, serta **Editor Teks SFTP Bawaan (`<= 1 MiB`)** dengan pintasan `Ctrl+S`.

### 5. Database Workspace (8 Engine, Multi-Tab)
- Mendukung **PostgreSQL, MySQL, MariaDB, SQL Server (TDS), SQLite, Redis, MongoDB, dan ClickHouse** — TLS via `rustls` (tanpa `libssl` sistem) + dukungan **Tunnel SSH**.
- Tampilan multi-tab ala phpMyAdmin/GoShell Windows: pohon `DATABASE` & `SISTEM`, tab Overview/Browse/Structure/SQL.
- **Impor URI / `.env`** (`postgres://`, `mysql://`, `mariadb://`, `redis://`, `mongodb://`, `sqlserver://`, `clickhouse://`).
- **Run Selected SQL**, **Destructive SQL Guard** (konfirmasi untuk `DROP`, `TRUNCATE`, serta `DELETE`/`UPDATE` tanpa `WHERE`), pengurutan klik header kolom, filter hasil, klik-ganda salin sel, dan ekspor **CSV / Markdown / TSV (Excel) / JSON / SQL `INSERT`**.

### 6. API Client Tersinkron Vault v3
- Klien HTTP bergaya Postman: Collections, Environments (`{{var}}` + variabel dinamis `{{$guid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}`), History, Params, Headers, Auth (Bearer/Basic/API Key), Body (JSON/GraphQL + variabel/Text), dan **Impor Postman v2.1 JSON** — seluruh data tersimpan & disinkronkan di Vault v3 dengan **format yang sama dengan GoShell Windows/Android** (lihat [Arsitektur §5](docs/ARSITEKTUR-LINUX.md#5-format-data-api-client-lintas-platform)).

### 7. Manajemen Team Terenkripsi E2E (GoCloud / Nextcloud)
- Enkripsi **X25519 + XChaCha20-Poly1305** & tanda tangan **Ed25519** langsung melalui Nextcloud OCS Share/WebDAV tanpa server perantara.
- Mendukung seluruh **5 jenis aset**: **Host SSH, Database, SSH Key, Snippet, dan Port Forward**.
- Modal **Tambah Aset Sekaligus**, pintasan **Bagikan ke Team** langsung dari kartu Host & Database, opsi **Bagikan tanpa rahasia**, peran `Master`/`Admin`/`Member`, usulan anggota, rotasi kunci saat pencabutan anggota, serta **Auto-Sync Cloud & Team** terjadwal dan pasca-perubahan.

### 8. Jaringan, Perangkat Keras, & Monitor Server
- **Port Forwarding** lokal (`-L`), remote (`-R`), dan SOCKS5 dinamis (`-D`).
- Konsol **Telnet** & **Serial Linux** (`/dev/ttyUSB*`, `/dev/ttyACM*`, `/dev/ttyS*`, `/dev/ttyAMA*`, `/dev/rfcomm*`) + sinyal break `tcsendbreak`.
- **X11 Forwarding** dengan deteksi otomatis `$DISPLAY` dan `xauth`, **Pemeriksa Update Paket Server** (`apt`/`dnf`/`zypper`/`pacman`/`apk`) tanpa root, dan **Monitor Server** (CPU, RAM, disk, uptime).

---

## Pintasan Keyboard Utama

| Pintasan | Fungsi |
| :--- | :--- |
| `Ctrl+T` | Buka tab shell lokal Linux baru |
| `Ctrl+K` | Palet pencarian cepat host |
| `Ctrl+Shift+S` | **Skrinsut** terminal aktif / tampilan ini (`Ctrl+Shift+Alt+S` = seluruh jendela) |
| `Ctrl+Shift+P` | Buka/tutup panel samping **Snippets** |
| `Ctrl+Shift+H` | Buka/tutup panel samping **Riwayat Perintah Sesi** |
| `Ctrl+Shift+K` | Buka/tutup panel samping **Kamus CLI** |
| `Ctrl+Shift+Enter` | Mode fokus terminal (sembunyikan sidebar) |
| `Ctrl +` / `Ctrl -` / `Ctrl 0` | Perbesar / perkecil / reset ukuran font terminal |
| `Ctrl+Enter` (Database) | Jalankan SQL (atau teks SQL yang diblok) |

---

## Instalasi Paket `.deb` (Debian & Ubuntu)

```bash
sudo apt update
sudo apt install ./dist-deb/GoShell_0.8.8_amd64.deb
```

Jalankan dari menu aplikasi desktop (**GoShell**) atau terminal:

```bash
goshell
```

> **Catatan Port Serial (`/dev/ttyUSB*` / `/dev/ttyACM*`):**
> Tambahkan akun Anda ke grup `dialout` lalu login ulang:
> ```bash
> sudo usermod -aG dialout "$USER"
> ```

---

## Membangun dari Kode Sumber

### Prasyarat Ubuntu 22.04 / 24.04 & Debian 12 / 13

```bash
sudo apt update
sudo apt install -y \
  build-essential clang pkg-config cmake patchelf dpkg-dev fakeroot \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev \
  librsvg2-dev libsecret-1-dev libudev-dev \
  xdg-utils libsecret-tools xauth wl-clipboard xclip
```

Pasang **Rust** (`>= 1.85`, edisi 2024) melalui `rustup` dan **Node.js 22 LTS**.

### Pengujian & Pemaketan

```bash
# 1. Uji crate inti (65+ test)
cargo test -p goshell-core

# 2. Uji backend Tauri Linux (21 test)
cargo test -p goshell

# 3. Uji tipe Svelte 5, build frontend, dan unit test utilitas (11 test)
npm ci
npm run build
npm test

# 4. Bangun installer produksi .deb
npx tauri build --bundles deb
```

### Skrip Otomasi WSL2 (`scripts/`)
- `scripts/wsl-test-core.sh` — pengujian `goshell-core`
- `scripts/wsl-test-tauri.sh` — pengujian backend Tauri Linux
- `scripts/wsl-build-ui.sh` — pemeriksaan tipe Svelte 5, Vite build, dan unit test Node
- `scripts/wsl-build-deb.sh` — pembuatan paket `dist-deb/GoShell_0.8.8_amd64.deb` beserta `SHA256SUMS-linux.txt` (mendukung injeksi build-time `GOSHELL_GOOGLE_CLIENT_ID` & `GOSHELL_GOOGLE_CLIENT_SECRET` dari luar repositori)
- `scripts/wsl-build-appimage.sh` — pembuatan paket portabel `dist-deb/GoShell_0.8.8_amd64.AppImage`
- `scripts/wsl-test-deb-install.sh` — uji instalasi `apt` dan uji jalan GUI di WSLg

---

## Daftar Uji Rilis Bare-Metal Linux (Debian 12 / Ubuntu 24.04)

- [ ] Instalasi bersih `sudo apt install ./GoShell_0.8.8_amd64.deb` tanpa peringatan dependensi.
- [ ] Uji sesi Wayland (GNOME/KDE) dan X11: salin/tempel clipboard (`wl-copy`/`xclip`), zoom font (`Ctrl +/-/0`), Split 2–4 panel, dan Broadcast terminal.
- [ ] Uji Linux Secret Service (`gnome-keyring`/`kwallet`) pada buka cepat vault (`HelloControl`).
- [ ] Uji OAuth Desktop Google Drive & Login Flow v2 GoCloud/Nextcloud membuka browser bawaan (`xdg-open`).
- [ ] Uji Auto-Sync Cloud & Team serta pembagian 5 jenis aset Team (Host, Database, SSH Key, Snippet, Port Forward).

---

## Lokasi Data Aplikasi di Linux

Mengikuti spesifikasi XDG Base Directory:
- Direktori Vault & konfigurasi: `~/.local/share/id.my.elkhair.goshell/` (dapat diarahkan ulang lewat `GOSHELL_DATA_DIR`)
- Berkas utama: `vault.goshell` beserta rotasi cadangan `vault.goshell.bak1`–`bak5`

---

## Privasi

GoShell tidak memakai analitik atau telemetri. Rincian data yang disimpan dan koneksi jaringan ada di
[docs/PRIVASI-LINUX.md](docs/PRIVASI-LINUX.md) dan <https://elkhair.my.id/kebijakan-privasi/#goshell-linux-macos>.

## Lisensi

Dirilis di bawah lisensi [MIT](LICENSE). Lihat [NOTICE.md](NOTICE.md) untuk daftar atribusi komponen sumber terbuka.
