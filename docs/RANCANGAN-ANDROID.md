# GoShell Android — Rancangan & Perencanaan Final

> Versi dokumen 1.0 · 2026-11-21 · status: **disetujui, belum dikerjakan**
> Dokumen induk: [RANCANGAN.md](RANCANGAN.md) (Windows). Bagian yang tidak disebut di sini mengikuti dokumen induk.

## 1. Ringkasan

GoShell Android adalah klien SSH untuk ponsel/tablet Android yang memakai **core Rust yang sama**
dengan versi Windows. Tiga prioritas, berurutan:

1. **Keamanan** — vault `GOSH` v2 yang sama, biometrik + Android Keystore, audit log berantai, tanpa jejak rahasia di luar vault.
2. **Sinkronisasi** — vault dari GoCloud (Nextcloud) dan/atau Google Drive; data yang dibuat di desktop langsung bisa dipakai.
3. **Terminal "rasa Linux"** — emulasi xterm-256color yang benar, keyboard terminal khusus, dukungan keyboard fisik.

**Di luar cakupan:** pembuatan/impor SSH key di Android, shell lokal / lingkungan Linux penuh ala Termux,
terminal lokal PowerShell/CMD/WSL, SSH agent.

## 2. Keputusan yang Sudah Disepakati

| # | Keputusan | Alasan singkat |
|---|---|---|
| K1 | UI **Kotlin + Jetpack Compose**, binding core via **UniFFI (Kotlin)** | Native, binding langsung dari core yang ada |
| K2 | Mesin terminal memakai library **`terminal-emulator` + `terminal-view` Termux**; seluruh UI di atasnya dibuat sendiri | Emulasi VT/xterm teruji; lisensi wajib diverifikasi di Fase 0 (target: Apache 2.0, kompatibel MIT) |
| K3 | Semua SSH lewat **russh di core** (Android tidak punya `ssh.exe`) | Menambah sesi shell PTY & port forwarding ke core |
| K4 | **Keyboard terminal di dalam aplikasi** sebagai mode bawaan (bukan IME sistem) | Ketikan tidak melewati keyboard pihak ketiga; tanpa izin/peringatan sistem |
| K5 | **SSH key hanya dipakai** dari vault yang tersinkron; tidak ada buat/impor key di Android | Permukaan serangan lebih kecil, key dikelola terpusat di desktop |
| K6 | **known_hosts masuk vault** dan ikut sinkron (berlaku juga untuk Windows) | Host yang sudah dipercaya di desktop terverifikasi di HP, mengurangi risiko MITM di jaringan publik |
| K7 | **Logika sync dipindah ke core Rust** (Nextcloud & Google Drive) | Satu implementasi untuk Windows, Android, dan macOS nanti |
| K8 | **`native-tls` diganti `rustls`** (+ `rustls-platform-verifier`) | Tidak perlu cross-compile OpenSSL ke Android; perilaku TLS sama di semua platform |
| K9 | **Tanpa shell lokal** di MVP; nanti ditambah **alat jaringan bawaan** (core) dan **integrasi Termux** | Kebutuhan lokal terpenuhi tanpa menanggung userland Linux (GPL, batasan `targetSdk`, risiko) |
| K10 | Min SDK **28** (Android 9), target SDK terbaru; ABI `arm64-v8a` + `x86_64` (emulator) | BiometricPrompt & Keystore modern; `armeabi-v7a` hanya bila ada perangkat lama |

## 3. Arsitektur

```
┌──────────────────────────── GoShell Android (Kotlin, Jetpack Compose) ────────────────────────────┐
│ Screens: Onboarding/Unlock · Hosts · Terminal (tab) · Known Hosts · Snippets · Audit · Sync · Akun │
│ AppState ── SyncService ── SessionService (foreground) ── Settings (DataStore, tanpa rahasia)      │
│ Terminal: TerminalView (Termux) ⇄ TerminalEmulator ⇄ ShellSession (core)                           │
│ Keyboard: GoKeyboard (in-app) · baris tombol ekstra · deteksi keyboard fisik                       │
│ Keamanan: BiometricPrompt + Android Keystore (bungkus kunci vault & token)                         │
├─────────────────────────────────────── binding Kotlin (UniFFI) ────────────────────────────────────┤
│ libgoshell_core.so (Rust, cargo-ndk)                                                               │
│  crypto vault keys ssh shell* forward* sftp proxy sync* known_hosts* db server_info audit validate │
└────────────────────────────────────────────────────────────────────────────────────────────────────┘
                                                                                   * = modul baru/diubah
```

## 4. Perubahan di Core Rust

Semua perubahan core juga dipakai Windows sehingga **wajib lulus uji regresi Windows**.

### 4.1 `shell.rs` — sesi shell interaktif (baru)
```rust
// Terimplementasi di core/src/shell.rs (Fase 1)
#[uniffi::export(with_foreign)]
pub trait ShellListener: Send + Sync {
    fn on_data(&self, data: Vec<u8>);                                   // dari thread latar
    fn on_closed(&self, exit_code: Option<u32>, error: Option<String>);
}

pub struct ShellOptions { term: String, cols: u32, rows: u32, env: Vec<EnvVar> }

impl ShellSession {
    async fn open(target: SshTarget, options: ShellOptions, listener: Arc<dyn ShellListener>) -> Result<Arc<Self>, CoreError>;
    fn write(&self, data: Vec<u8>) -> Result<(), CoreError>;   // tidak memblokir (antrean)
    fn resize(&self, cols: u32, rows: u32);
    fn disconnect(&self);                                      // `close()` dipakai AutoCloseable di Kotlin
    fn is_open(&self) -> bool;
    fn target(&self) -> String;
}
```
- `pty-req` (`xterm-256color` bawaan; nilai `TERM` divalidasi) → `env` (boleh ditolak server) → `shell`; keepalive 30 dtk.
- Jump host & proxy memakai `JumpTarget`/`HostProxy` yang sudah ada; `validate_host()` tetap dipanggil.
- Audit: `ssh.session.start|end` dicatat oleh core (di Windows dicatat app).

### 4.2 `forward.rs` — port forwarding (baru, Fase 2)
- Local (`channel_open_direct_tcpip`), Remote (`tcpip_forward`), Dynamic (SOCKS5 lokal).
- Bind default hanya `127.0.0.1`. Bind ke alamat lain wajib dipilih eksplisit + peringatan.
- Audit: `forward.start|stop`.

### 4.3 `known_hosts` di vault (K6)
- Koleksi baru `VaultData.known_hosts`: `id, host, port, key_line, algorithm, fingerprint, added_at, device, updated_at, deleted`.
- Lookup: vault dulu. Di Windows, file `%USERPROFILE%\.ssh\known_hosts` tetap dibaca untuk kompatibilitas.
- Windows: entri vault ditulis ke file milik GoShell (`%LOCALAPPDATA%\GoShell\known_hosts`) dan diberikan ke
  `ssh.exe` via `-o UserKnownHostsFile="<file GoShell>" "<file user>"`.
- **Konflik antarperangkat** (host:port sama, kunci beda) **tidak pernah diselesaikan otomatis**. Kedua entri ditandai
  konflik, koneksi ditolak, dan pengguna diarahkan ke halaman Known Hosts. Audit `hostkey.conflict`.
- Terimplementasi (Fase 1): `id` = hash(host, port, kunci) sehingga trust yang sama di dua perangkat tergabung jadi satu
  record; nama host disimpan huruf kecil. API: `Vault.enable_known_hosts()` (aktif selama vault terbuka; tanpa ini
  perilaku 0.1 = file OpenSSH), `known_hosts()`, `known_host_conflicts()`, `delete_known_host(id)`,
  `import_known_hosts_file(path)` (migrasi `~/.ssh/known_hosts`, baris hashed/`@marker` dilewati),
  `export_known_hosts_file(path)` (untuk `ssh.exe`; host berkonflik tidak ditulis). Error baru `HostKeyConflict`.
  Saat vault aktif, `known_hosts_trust` menulis ke vault saja; file OpenSSH tetap dibaca untuk host lama.

### 4.4 `sync.rs` — sinkronisasi di core (K7)
- Nextcloud: Login Flow v2 (start/poll), WebDAV GET/PUT dengan `If-Match`/`If-None-Match`, cabut app password.
  Aturan dokumen induk §9a tetap berlaku (HTTPS wajib, login & polling di server yang sama).
- Google Drive: app menangani OAuth (PKCE + `state`) dan memberikan access token ke core; core memanggil Drive REST `appDataFolder`.
- Merge memakai `updated_at` + tombstone yang sudah ada; tag AEAD diverifikasi sebelum data dipakai.
- Token **tidak** disimpan di core. Penyimpanan token tanggung jawab platform (DPAPI / Keystore).
- Terimplementasi (Fase 1): `nextcloud_normalize_server`, `nextcloud_login_start` / `nextcloud_login_poll` (app membuka
  `login_url` di browser/Custom Tab dan polling tiap ±2 dtk), `nextcloud_revoke`, `cloud_fetch_vault(provider)`
  (perangkat baru), `Vault.sync(providers)` (gabung semua penyedia → unggah ke yang tertinggal; 412 → ulang sekali).
  Redirect HTTP tidak diikuti; kredensial Nextcloud hanya dikirim ke URL di bawah server akun. Error baru
  `CloudAuth{provider}` (login ulang), `Cloud{msg}`, `SyncConflict`. Google Drive belum punya kontrol konkurensi
  (sama seperti 0.1) — rencana: `If-Match` dengan ETag/`headRevisionId` Drive.

### 4.5 TLS → rustls (K8)
| Komponen | Perubahan |
|---|---|
| reqwest | `rustls-tls` |
| tokio-postgres | `tokio-postgres-rustls` |
| mysql_async | fitur `rustls-tls` |
| tiberius | fitur `rustls` |
| redis | `tokio-rustls-comp` |
| mongodb | rustls (default) |
- Perilaku §8.3 dokumen induk (validasi default, CA kustom, tanpa fallback plaintext) **harus tetap sama**. Uji ulang semua engine.
- Bila `aws-lc-sys` (russh) gagal di NDK: pakai backend `ring`.

### 4.6 Kompatibilitas vault antarversi
- Field baru selalu `#[serde(default)]`.
- **Risiko:** GoShell Windows 0.1 yang membaca vault baru lalu menyimpannya akan **membuang** `known_hosts`.
  Mitigasi (terimplementasi sebagai `VaultData.schema`, bukan nomor versi app): skema dinaikkan ke
  `VAULT_SCHEMA = 2` begitu vault berisi known_hosts. Core 0.2+ menolak **membuka** maupun **menggabungkan** vault
  berskema lebih tinggi (`VaultTooNew`). Versi 0.1 yang belum mengenal field ini tidak bisa dicegah, jadi
  **rilis Windows 0.2 (dengan K6–K8) wajib sudah terpasang di semua perangkat sebelum Android dipakai**.

## 5. Terminal

### 5.1 Tampilan & emulasi
- `TERM=xterm-256color`, truecolor, UTF-8 penuh, mouse reporting, bracketed paste, alternate screen
  (vim, htop, tmux, mc harus tampil benar).
- Font monospace bawaan + opsi Nerd Font; pinch untuk zoom font; skema warna (gelap, terang, Solarized, dll.).
- Scrollback dapat diatur (bawaan 5.000 baris); pilih & salin teks dengan tekan lama.
- Banyak tab sesi; geser tepi layar untuk pindah tab.
- Reconnect: notifikasi saat putus, tombol sambung ulang (tanpa reconnect otomatis diam-diam).

### 5.2 Keyboard (K4)

| Mode | Kapan | Isi |
|---|---|---|
| **GoKeyboard** (bawaan) | Terminal disentuh, tidak ada keyboard fisik | QWERTY + baris Ctrl/Alt/Esc/Tab/panah/Fn/PgUp/PgDn/Home/End; modifier lengket (sekali/kunci); tekan lama untuk simbol; geser untuk panah; tata letak & baris ekstra dapat diatur |
| **Keyboard sistem + baris ekstra** | Dipilih pengguna (swipe/dikte) | Baris tombol ekstra di atas keyboard; `IME_FLAG_NO_PERSONALIZED_LEARNING`, tanpa saran/koreksi otomatis |
| **Keyboard fisik** | Terdeteksi otomatis (`Configuration.keyboard`, `InputManager` listener) | Keyboard layar disembunyikan, tersisa bar tipis; Ctrl/Alt/Meta benar; pintasan Ctrl+Shift+C/V, Ctrl+Tab, Ctrl+Shift+T/W; opsi CapsLock→Ctrl; dukungan Samsung DeX/Chromebook |

Tambahan: tombol volume sebagai Ctrl/Esc (opsional), bar snippet satu sentuh, paste dengan konfirmasi bila teks berisi baris baru.

### 5.3 Alat jaringan bawaan & integrasi Termux (K9, Fase 3)
- **Alat bawaan (core, teraudit):** ping/cek TCP, DNS lookup, traceroute, cek sertifikat TLS, dan tes koneksi SSH.
  Ditampilkan sebagai halaman "Alat", bukan shell bebas.
- **Integrasi Termux:** bila Termux terpasang, tombol "Buka di Termux". Tidak ada pertukaran rahasia ke Termux.

## 6. Keamanan

### 6.1 Pemetaan dari Windows

| Windows | Android |
|---|---|
| Windows Hello + TPM (`GSH2`) | BiometricPrompt (`BIOMETRIC_STRONG`) + kunci AES-GCM di Android Keystore (StrongBox bila ada), `setUserAuthenticationRequired(true)`, `setInvalidatedByBiometricEnrollment(true)` → membungkus kunci vault |
| DPAPI / Credential Manager (token Nextcloud & Google) | Dibungkus kunci Keystore terpisah (tanpa syarat biometrik), disimpan di penyimpanan privat app |
| Askpass broker, session key sementara | **Tidak diperlukan.** Rahasia langsung dari vault ke russh di memori proses |
| `%USERPROFILE%\.ssh\known_hosts` | Di dalam vault (K6) |

### 6.2 Kontrol khusus mobile
- `FLAG_SECURE` di semua layar (blokir screenshot, rekam layar, pratinjau recents).
- Vault terkunci otomatis saat app ke background > N detik (bawaan 60 dtk) dan saat idle (bawaan 5 mnt). Kunci di memori di-zeroize.
- Sesi SSH yang berjalan tetap hidup saat vault terkunci (hanya UI yang dikunci). Opsi: putuskan semua sesi saat terkunci.
- `android:allowBackup="false"` + `dataExtractionRules` mengecualikan semua data dari backup cloud & transfer perangkat.
- Clipboard: ditandai `EXTRA_IS_SENSITIVE`, dihapus otomatis setelah 60 detik bila berisi data dari vault.
- Field password: `TYPE_TEXT_VARIATION_PASSWORD` + `IME_FLAG_NO_PERSONALIZED_LEARNING`.
- Tidak ada izin selain `INTERNET`, `FOREGROUND_SERVICE(_SPECIAL_USE)`, `POST_NOTIFICATIONS`, `USE_BIOMETRIC`.
- Riwayat perintah: filter rahasia yang sama dengan Windows (§7 #10 induk) di sisi Kotlin; bisa dimatikan.
- Deteksi root/emulator: **peringatan** saja (tidak memblokir), tercatat di audit `device.untrusted`.
- Rekaman sesi terminal (`.gslog`): **nonaktif** secara bawaan di Android.

### 6.3 Izin edit data di Android

| Data | Android |
|---|---|
| SSH key | Hanya pakai (read-only). Tidak bisa buat, impor, ekspor, atau melihat private key |
| Host, snippet | Boleh tambah/edit/hapus, tercatat di audit |
| Known hosts | Boleh mempercayai host baru (dialog fingerprint), hapus entri; ikut sinkron |
| Ganti master password | Tidak; hanya dari desktop. Android menangani `KeyMismatch` dengan meminta password baru (`adopt_remote`) |
| Koneksi DB, forward | Mengikuti fase fitur |

### 6.4 Tambahan model ancaman

| Ancaman | Kontrol |
|---|---|
| HP hilang/dicuri saat terkunci | Vault terenkripsi + Keystore berbasis hardware; tanpa biometrik/master password data tidak terbaca |
| HP diambil saat app terbuka | Kunci otomatis background/idle, `FLAG_SECURE` |
| Keyboard pihak ketiga merekam ketikan | GoKeyboard bawaan; flag tanpa pembelajaran pada keyboard sistem |
| MITM di Wi-Fi publik | known_hosts tersinkron dari desktop; host baru wajib dikonfirmasi; konflik kunci ditolak |
| Backup cloud membocorkan data | Backup & transfer dimatikan |
| App lain membaca data | Sandbox app; tidak ada `ContentProvider` atau file yang diekspor; ekspor audit hanya lewat share sheet atas aksi pengguna |

## 7. Penyimpanan Data Android

| Lokasi | Isi | Enkripsi | Sinkron |
|---|---|---|---|
| `filesDir/vault.goshell` | Vault (host, key, snippet, known_hosts, dll.) | Ya (vault) | Ya |
| `filesDir/audit/audit-YYYY-MM.log` | Audit log berantai | Ya | Tidak |
| `filesDir/secure/vault-key.bin` | Kunci vault terbungkus Keystore (biometrik) | Ya (Keystore) | Tidak |
| `filesDir/secure/tokens.bin` | App password Nextcloud, refresh token Google | Ya (Keystore) | Tidak |
| DataStore `settings` | Preferensi UI, keyboard, tema | Tidak (tanpa rahasia) | Tidak |
| `filesDir/command-history.json` | Riwayat perintah (terfilter) | Tidak | Tidak |
| `cacheDir` | Sementara (tanpa rahasia) | — | Tidak |

## 8. Sinkronisasi (alur)

**Perangkat baru:** onboarding → pilih GoCloud/Google → login (Custom Tab) → unduh vault → masukkan master password
→ `Vault::unlock` → tawarkan aktivasi biometrik.

**Sehari-hari:** buka app → buka vault → tarik & merge (bila online) → pakai → perubahan disimpan lokal →
unggah (`If-Match`; 412 → tarik, merge, ulangi). Offline: pakai salinan lokal, unggah saat online.

- Google: OAuth Client ID tipe **Android** (package `id.my.elkhair.goshell` + SHA-1 sertifikat penandatangan: Play App Signing kunci klasik, post-quantum beta, kunci sebelumnya, dan upload/rilis) di project Google Cloud `goshell` (`625349121618`, status *In production*), scope `openid email profile drive.appdata`.
- Nextcloud / GoCloud: alamat server bawaan `https://` (diisi manual oleh pengguna); nama tampil akun mengambil **Full Name (`displayname`)** lewat OCS API `/ocs/v2.php/cloud/user`, fallback ke email lalu username.
- Audit: `sync.push|pull|conflict`, `sudo.autofill`, `team.skip_conflict`.

## 9. Fase & Kriteria Selesai

### Fase 0 — Fondasi (± 2 minggu) — ✅ selesai 2026-11-21 (kecuali catatan)
- [x] Lisensi: `terminal-emulator` + `terminal-view` Termux **Apache 2.0** (sisa termux-app GPLv3 — tidak dipakai).
      JitPack `com.termux.termux-app:terminal-view` (rilis terbaru v0.118.3).
- [x] `cargo-ndk` build `arm64-v8a` & `x86_64` (`scripts/build-core-android.ps1`); binding Kotlin UniFFI
      (`core/uniffi.toml`: `close` → `disconnect` di Kotlin karena bentrok dengan `AutoCloseable`); proyek Gradle `apps/android`.
- [x] Migrasi rustls (K8): `core/src/tls.rs`; native-tls & OpenSSL hilang dari dependensi; `cargo test` lulus +
      uji TLS lokal baru (CA tak dikenal ditolak, CA kustom diterima, nama host salah ditolak, tanpa-validasi eksplisit).
      Sekaligus memperbaiki bug Windows 0.1: **TLS MySQL/MariaDB panic** (mysql_async tanpa backend TLS).
      ⬜ Belum: uji TLS ke server DB sungguhan (Docker tidak jalan di PC dev) & build ulang app Windows dengan core ini.
- [x] Bukti konsep di emulator Android 15 (x86_64): vault buatan core di Windows (`examples/buat_vault_uji.rs`) dibuka
      di Android; dialog fingerprint muncul dengan SHA256 yang sama persis dengan server uji; *Batal* → tidak dipercaya
      (dialog muncul lagi); *Percayai* → login password + daftar folder SFTP; sambung ulang tanpa dialog;
      file privat app ber-izin 600/700; audit log terenkripsi terbentuk; `FLAG_SECURE` aktif.
      Server uji tidak mendukung `exec`, jadi pengganti `uname -a` adalah login + listing SFTP.

**Catatan lingkungan dev (Windows):**
- `android`/`sdkmanager`/`avdmanager` (Java) gagal "Unable to establish loopback connection" bila path `TEMP` panjang
  (batas socket AF_UNIX). Jalankan dengan `TEMP=TMP=D:\tmp` dan `JAVA_TOOL_OPTIONS=-Djdk.net.unixdomain.tmpdir=D:\tmp`.
- Build debug `libgoshell_core.so` ±300 MB per ABI (belum strip); Gradle men-strip-nya bila `ndkVersion` diisi → APK debug ±110 MB.
  Build rilis (`-Release`, LTO) jauh lebih kecil.
- Argon2id di build debug lambat; ukur ulang waktu buka vault di build rilis pada perangkat nyata.

### Fase 1 — Windows 0.2 (prasyarat) + inti core (± 3 minggu)
- [x] Core (branch `android`, 2026-11-21): `shell.rs`, known_hosts di vault + konflik, `VaultData.schema`, `sync.rs`.
      Tes: `tests/shell_session.rs` (PTY, echo, resize, exit, disconnect), `tests/known_hosts_vault.rs`,
      `tests/sync_nextcloud.rs` (mock Nextcloud: login, salinan pertama, pemulihan, gabung dua arah, pencabutan),
      unit test konflik/skema/impor-ekspor. 37 tes unit + 10 tes integrasi lulus; APK Android ter-build dengan API baru.
      ⬜ Sync Google Drive belum diuji (butuh OAuth client); 412 Nextcloud hanya teruji di app Windows 0.1.
- [ ] Windows memakai sync dari core (ganti `Nextcloud.cs`/`DriveClient`), known_hosts vault
      (`enable_known_hosts`, impor `~/.ssh/known_hosts` sekali, `export_known_hosts_file` + `UserKnownHostsFile` untuk ssh.exe).
      Menyentuh app Windows → dikerjakan bersama sesi/branch Windows.
- [ ] Rilis Windows 0.2.

**Selesai bila:** semua uji E2E Windows di STATUS.md lulus ulang memakai core baru.

### Fase 2 — MVP Android v0.1 (± 6–8 minggu)

Iterasi 1 (2026-11-21) — status: 🟢 teruji di emulator · 🟡 terkompilasi, belum teruji · ⬜ belum.
- 🟢 Buat/buka vault dengan master password; `enable_known_hosts` + audit aktif saat dibuka; `FLAG_SECURE`.
- 🟡 Buka dengan biometrik (`core/BiometricUnlock.kt`: AES-256-GCM di Keystore, StrongBox bila ada,
  `BIOMETRIC_STRONG`, tidak berlaku bila biometrik baru didaftarkan) — emulator belum punya sidik jari terdaftar.
- 🟡 Kunci otomatis (60 dtk di latar, 5 mnt idle) — kode ada, belum diuji waktu nyata.
- 🟢 Daftar host dari vault (grup, warna, cari); 🟢 buka terminal ke host (password; key & jump host via
  `core/HostTargets.kt` 🟡).
- 🟢 Terminal: `TerminalView` Termux disalin ke `termview/` (TerminalSession lokal diganti `TermSession` → `SshTermSession`
  di atas `ShellSession` core); dialog fingerprint (host baru → percayai → tersimpan di vault, sambung berikutnya tanpa
  dialog); `exit`/Ctrl+D → "Sesi selesai (exit 0)"; sambung ulang; tab sesi. OSC 52 (server menulis clipboard) diabaikan;
  paste lewat bracketed paste; keyboard sistem tanpa pembelajaran (`IME_FLAG_NO_PERSONALIZED_LEARNING`, input berbasis karakter).
- 🟢 Keyboard fisik: deteksi (`qwerty` + tidak tersembunyi) → baris ekstra & keyboard layar disembunyikan; Ctrl+D lewat
  keyboard fisik sampai ke server; Ctrl+Shift+V = tempel. 🟡 Baris tombol ekstra (ESC/CTRL/ALT/TAB/panah/HOME/END/PGUP/PGDN,
  modifier sekali-tekan & kunci dengan tekan lama) — emulator melaporkan keyboard fisik sehingga baris tidak tampil.
- 🟡 Foreground service `specialUse` selama ada sesi (notifikasi tanpa nama host).
- ⬜ GoKeyboard (keyboard di dalam app, K4) · ⬜ Sync GoCloud/Google (login Custom Tab, simpan token di Keystore,
  pulihkan vault di perangkat baru) · ⬜ halaman Known Hosts (termasuk konflik) · ⬜ halaman Audit · ⬜ edit host & snippet ·
  ⬜ opsi "baris ekstra: otomatis/selalu/sembunyi" · ⬜ izin notifikasi Android 13+.

Iterasi 2 (2026-11-22):
- 🟢 Sync GoCloud: Login Flow v2 (browser), app password di `core/SecureStore.kt` (AES-GCM, kunci Keystore),
  sync saat vault dibuka + tiap 5 menit + setelah mempercayai host; diuji terhadap server tiruan
  (`adb reverse tcp:8090` → `http://127.0.0.1:8090`): login → unggah salinan pertama (`GOSH`) → data app dihapus →
  "Pulihkan dari GoCloud" → master password → host **dan known_hosts** kembali; sambung ke host tanpa dialog fingerprint.
  🟡 Ganti master password di perangkat lain (`NeedsPassword` → `adopt_remote`) — kode ada, belum diuji di app.
  ⬜ Google Drive (butuh OAuth Client ID Android).
- 🟢 Halaman Pengaturan, Known Hosts (daftar, konflik, hapus), Audit (status integritas OK, 30 hari).
  🟡 Ekspor CSV lewat share sheet (FileProvider `cache/export` saja).
- 🟢 Kunci otomatis setelah 60 dtk di latar (diuji 68 dtk → layar "Vault terkunci").
- 🟢 Baris tombol ekstra (mode Otomatis/Selalu/Sembunyi): CTRL sekali-tekan + `d` → Ctrl+D sampai ke server.
- 🟡 GoKeyboard (keyboard di dalam app, bawaan): huruf/angka/simbol 3 lapis, shift & caps lock, CTRL, ⌫/spasi berulang;
  keyboard sistem diputus dari terminal (`onCheckIsTextEditor` = false) saat GoKeyboard aktif. Emulator selalu
  melaporkan keyboard fisik sehingga GoKeyboard belum tampil saat diuji — perlu HP sungguhan.
- Uji build debug saja: `am start ... --es goshell.server <url>` mengisi alamat server GoCloud bawaan (diabaikan di rilis).
- Catatan: satu permintaan *mulai login* (tanpa kredensial) sempat terkirim ke gocloud.gorontaloprov.go.id saat uji;
  menutup dialog login kini otomatis menghentikan polling (coroutine terikat dialog).

Iterasi 3 (2026-11-22) — penyelesaian Fase 2:
- 🟢 Tambah/ubah/hapus host (key hanya dipilih dari Keychain tersinkron, jump host, proxy, grup, tag, warna) —
  host baru → dialog fingerprint server kedua (kunci berbeda) muncul dengan benar.
- 🟡 Snippet: kelola (tab Snippet) + tombol ⚡ di terminal menempel perintah (bracketed paste, tidak langsung dieksekusi).
- 🟡 Google Drive lewat Google Identity Services (Authorization API, scope `drive.appdata`, token berumur pendek,
  tanpa client secret/refresh token di app): hubungkan, sync, "Pulihkan dari Google Drive". **Butuh OAuth Client ID
  tipe Android** (package + SHA-1) di Google Cloud Console sebelum bisa dipakai — belum diuji.
- 🟢 Izin notifikasi Android 13+ diminta saat sesi pertama dibuka.
- 🟢 Tata letak edge-to-edge (Android 15+): bar tab terminal tidak lagi tertutup status bar (bug ditemukan saat uji).
- 🟢 Pesan error core dipetakan ke bahasa Indonesia tanpa `msg=` mentah.
- 🟢 Kunci otomatis tidak memotong alur yang dibuka app sendiri (pemilih file, biometrik, login): batas latar memakai
  batas idle (5 mnt), bukan 60 dtk (bug ditemukan saat uji — hasil pemilih file hilang karena vault terkunci).

Daftar asli:
- [ ] Onboarding, unlock master password + biometrik, kunci otomatis, kontrol §6.2.
- [ ] Sync GoCloud + Google, merge, offline.
- [ ] Daftar host (grup, tag, warna, cari), edit host & snippet.
- [ ] Terminal: tab, jump host, proxy, dialog fingerprint, Known Hosts, reconnect manual.
- [ ] Keyboard: GoKeyboard, mode keyboard sistem + baris ekstra, deteksi keyboard fisik & pintasan.
- [ ] Foreground service selama ada sesi aktif.
- [ ] Halaman Audit (filter, status integritas, ekspor CSV via share sheet).

**Selesai bila:** host & key yang dibuat di Windows terpakai di Android setelah sync; host yang dipercaya di Windows
tidak memunculkan dialog di Android; vim/htop/tmux tampil benar; uji keamanan §10 lulus.

Iterasi 4 (2026-11-22) — identitas & tampilan:
- Package/application ID: **`id.my.elkhair.goshell`** (T2). Paket lama `id.go.gorontaloprov.goshell` harus dihapus manual
  dari perangkat uji (data tidak berpindah — vault dipulihkan lewat GoCloud/Google atau dibuat ulang).
- Ikon adaptif dari logo neon "#" (latar ungu gelap, zona aman), ikon bertema/monokrom Android 13+, ikon notifikasi siluet,
  splash screen Android 12+, logo di layar buka vault & Pengaturan.
- Tema Material 3 merek (ungu → magenta → oranye di latar ungu sangat gelap), sudut membulat, kartu host dengan avatar ikon OS,
  tag berwarna, navigasi bawah berikon, FAB "+ Host", bottom sheet aksi host, ikon status sync, Pengaturan berbentuk kartu,
  keadaan kosong berikon, ikon di SFTP/Forward/DB/Alat/terminal.
- APK rilis 3 ABI (`arm64-v8a`, `armeabi-v7a` untuk HP 32-bit seperti Galaxy A10s, `x86_64` emulator): ±71 MB.
  Terpasang di Galaxy A33 5G (Android 16) & Galaxy A10s (Android 11). Masih ditandatangani **kunci debug** (uji).
- Build debug saja: `am start ... --ez goshell.screenshots true` mematikan FLAG_SECURE untuk meninjau desain.

### Fase 3 — v0.2 Android (± 4 minggu) — dikerjakan 2026-11-22
- 🟢 SFTP satu panel (`ui/SftpScreen.kt`): daftar folder, masuk/keluar folder, buat folder, ganti nama, hapus;
  **unduh** ke lokasi pilihan pengguna (SAF `CreateDocument`) dan **unggah** banyak file (SAF `OpenMultipleDocuments`),
  lewat folder sementara privat `cache/sftp` yang dibersihkan; file kosong dihapus bila unduhan gagal; sambung ulang
  otomatis sekali bila sesi putus. Diuji: unduh `catatan.txt` (isi benar), unggah ke `/dokumen`, buat folder.
- 🟢 Port forwarding L/R/D — core `forward.rs` (`Forwarder`): Local `direct-tcpip`, Remote `tcpip-forward` +
  kanal `forwarded-tcpip` (rute per port di handler klien), Dynamic = SOCKS5 (tanpa auth, CONNECT, IPv4/IPv6/domain).
  Bind non-loopback wajib izin eksplisit (`allow_non_loopback`) + peringatan di UI. Tes core `tests/forward_tools.rs`
  (L, D, R lewat server uji yang kini mendukung `tcpip-forward`; bind 0.0.0.0 tanpa izin ditolak; SOCKS dengan auth ditolak).
  App: tab Forward (kelola, start/stop, jumlah koneksi); diuji `-L 127.0.0.1:8080 → 127.0.0.1:80` dari emulator.
- 🟢 Foreground service menjaga terminal, forwarding, **dan** layar SFTP/Info/DB yang terbuka (bug ditemukan saat uji:
  sesi SFTP putus ketika pemilih file membuat app ke latar).
- 🟢 Alat jaringan (core `tools.rs`, tab Alat): Ping TCP (4×, ms), DNS, cek sertifikat TLS (subjek, penerbit, masa berlaku,
  SAN, protokol, panjang rantai, SHA-256, tepercaya/tidak + alasan) — diuji di emulator & tes core (CA kustom vs tak dikenal).
  ICMP ping/traceroute tidak tersedia (butuh root). Tombol "Buka Termux" bila Termux terpasang (tanpa berbagi data).
- 🟡 Info server (`ServerMonitor`): spesifikasi + pemakaian live tiap 3 dtk — server uji tidak mendukung `exec`, jadi
  hanya jalur error yang teruji; perlu server Linux sungguhan.
- 🟢 Layout tablet/layar lebar (≥ 840 dp): daftar di kiri, terminal di kanan (diuji dengan `wm size 1600x2560`).

### Fase 4 — v0.3 Android — dikerjakan 2026-11-22
- 🟢 Klien database (tab DB): koneksi dari vault (tambah/ubah/hapus, TLS terverifikasi bawaan + peringatan, CA kustom,
  lewat tunnel SSH), editor query, hasil berbentuk tabel, daftar tabel (ketuk = pratinjau 100 baris). Diuji dengan SQLite
  lokal (create/insert/select). 🟡 PostgreSQL/MySQL/SQL Server/Redis/MongoDB/ClickHouse belum diuji (tanpa server DB/Docker).
- ⬜ Feature flag Cargo untuk driver DB (ukuran APK): belum — AAB Play Store membagi unduhan per ABI secara otomatis.

### Riwayat Rilis Produksi (v1.0.0 – v1.3.2)

#### v1.0.0 (`versionCode = 100`, 2026-11-22)
- Rilis produksi pertama bertanda tangan kunci rilis (`CN=GoShell, O=eLKhair dev, C=ID`), paket `id.my.elkhair.goshell`, 3 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`), AAB + APK + aset Play Store.

#### v1.0.1 (`versionCode = 101`, 2026-11-24)
- Perbaikan diagnostik otorisasi Google Drive (`GoogleDrive.kt`): menampilkan kode status `ApiException` & alasan galat yang dapat ditindaklanjuti serta logcat `GoShellGoogle`.
- Penuntasan konfigurasi OAuth Android di Google Cloud Console (`625349121618`): seluruh SHA-1 Play App Signing (kunci klasik, post-quantum beta, kunci sebelumnya `C6:0F:11:…`, dan upload key) terdaftar dan login Google Drive versi Play Store berfungsi penuh.

#### v1.0.2 (`versionCode = 102`, 2026-11-25)
- **Kompatibilitas `VAULT_SCHEMA = 3`** dengan GoShell Desktop: field Team & API Client dipertahankan utuh saat baca/gabung/simpan.
- **Cadangan vault otomatis** berotasi (`vault.goshell.bak1`–`bak5`, maks. 1× per 60 detik) sebelum menimpa vault.
- **Desain ulang halaman login (`UnlockScreen.kt`):** responsif 2 kolom pada tablet lanskap (brand & ringkasan fitur kiri, kartu form kanan), hapus subjudul *"Klien SSH aman · vault terenkripsi"*, teks *"Pulihkan dari Nextcloud/GoCloud"*, default server `https://` (ketik manual).
- **Split-screen tablet yang dapat digeser (*resizable*):** pegangan seret vertikal (`16dp`, ketuk 2× untuk toggle) dengan mode bilah ikon host ringkas (`CompactHostsRail`, `72dp`) saat digeser mendekati ujung kiri.
- **Ikon aplikasi diperkecil (70%)** di semua densitas (`mdpi`–`xxxhdpi`) agar logo `#` proporsional di *safe zone* adaptive icon.

#### v1.1.0 (`versionCode = 110`, 2026-11-27)
- **Sinkronisasi `core` dari GoShell Desktop (v0.6.2):** modul penuh `team.rs`, `server_info.rs` (`check_server_updates`), dan profil akun Nextcloud (`nextcloud_user_profile` untuk Full Name/email).
- **Manajemen Team (`TeamScreen.kt`):** buat team, undang anggota (salin kode undangan), gabung, sinkronisasi team, review/setujui/tolak usulan, cabut anggota, keluar/bubarkan, badge `TEAM` di daftar Host, serta tata letak 2 panel di tablet.
- **Editor Teks SFTP + Auto-Upload (`SftpScreen.kt`):** edit file teks `≤ 1 MB` langsung di aplikasi (2 panel di tablet lanskap).
- **API Client Ringan (`ApiClientScreen.kt`):** membaca koleksi & environment `api_store_json` dari GoShell Desktop, substitusi `{{variabel}}`, kirim HTTP, pratinjau JSON rapi (2 panel di tablet).
- **Database 2 panel + Ekspor CSV/JSON** (`DatabaseScreen.kt`), **Status Online Host** (TCP ping + ms di `HostsScreen.kt`), **Cek Pembaruan Paket Server** (`ServerInfoScreen.kt`).
- **Terminal:** 7 tema warna (`TerminalThemes.kt`, tersinkron via `Host.terminalTheme`), **Broadcast** multi-tab, **Rekaman Sesi** asciicast v2 (`.cast`), pintasan keyboard fisik (`Ctrl+Tab`, `Ctrl+B`, `Ctrl+Shift+V`), serta penghapusan teks `core 0.1.0` pada halaman Tentang.

#### v1.1.1 (`versionCode = 111`, 2026-11-29)
- **P1.1 Pengaman Auto-Isi Password `sudo` (`SudoGuard.kt` + 22 unit test JVM di `SudoGuardTest.kt`):** port penuh dari `SudoGuard.cs` Windows v0.7.7 — siaga 15 detik hanya dari perintah `sudo` yang dieksekusi pengguna, validasi baris terakhir setelah `\n`, gema perintah, kecocokan username host, wajib konfirmasi untuk `Password:` polos atau sesi SSH/telnet/mosh bersarang, cek ulang ±150 ms sebelum kirim, batas konfirmasi 60 detik, anti-lockout PAM, dan audit `sudo.autofill` tanpa password.
- **P1.2 Pengaman Data Team (`core/src/team.rs` v0.7.7):** cegah data team menimpa record pribadi ber-ID sama (`owned_by_team` + audit `team.skip_conflict`), paksa `agent_forwarding = false` & `x11_forwarding = false` untuk semua host team, dukungan peran `Admin` dan tampilan nama lengkap/email anggota (`TeamScreen.kt`), terverifikasi unit test Rust `data_team_tidak_menimpa_milik_pribadi_dan_mematikan_agent_x11`.
- **P3 Perapian:** versi crate `core/Cargo.toml` disamakan ke `1.1.1`; timeout mock Nextcloud di `core/tests/sync_nextcloud.rs` dinaikkan ke 30 detik (`300 × 100 ms`).

#### v1.1.2 (`versionCode = 112`, 2026-12-11)
- **Kompatibilitas Team dengan Windows ≥ 0.8.2 (`core/src/team.rs` setara branch `windows` sebelum schema 4 fase A (`419d0be^`, Windows 0.8.7)):** sync Team dua arah tanpa menghapus item baru Ketua/Admin (`apply_master_bundle(merge)`, `local_is_newer`, `keep_absent`, `api_shared_at`); Admin mengeluarkan anggota biasa lewat permintaan yang dieksekusi Ketua (`remove_requests`); akses dicabut otomatis setelah share team hilang 3× sync (`purge_team_local`); `team_dissolve(delete_assets)` mengembalikan daftar kredensial yang perlu dirotasi; `TeamSyncReport.revoked_teams` ditampilkan setelah sync.
- **Field vault Windows tidak lagi terbuang:** `db_meta_json`/`db_meta_updated_at` (metadata diagram DB, ikut sync terbaru-menang).
- **Lihat kata sandi tersimpan dengan verifikasi (`RevealGuard.kt`, `SecretField`):** biometrik/PIN perangkat atau master password (`Vault::verify_password`, waktu-konstan), durasi 15 dtk–15 mnt di Pengaturan, dicabut saat vault dikunci, audit `secret.reveal`.
- **Kamus CLI & shortcut (`CliDictionary.kt`):** port `CliDictionary.cs` Windows, entri bawaan + kustom, notasi teks → urutan byte terminal; tombol di toolbar terminal.
- **Cek pembaruan paket server semua distro (`core/src/server_info.rs`):** apt, dnf/yum, zypper, pacman, apk, xbps, FreeBSD pkg; tampilan "Data lama", "Cek gagal", "Tidak didukung".
- **Nama penyedia "GoCloud/Nextcloud"** di semua teks UI (identitas penyedia di core tidak diubah).
- **Pengujian:** tes e2e `core/tests/team_nextcloud.rs` dan mock Nextcloud multi-user (`scripts/test-nextcloud-mock.py`) disalin dari Windows.

#### v1.2.0 (`versionCode = 120`, 2026-12-11)
- **Schema vault 4 fase A** (sama dengan core Windows 1.2.0 & Linux): `VAULT_SCHEMA = 4` sebagai batas baca, titik tulis tetap menulis 3 (`SCHEMA_KNOWN_HOSTS`, `SCHEMA_TEAM`). Vault dari Windows/Linux yang kelak menulis schema 4 (fase B) tetap bisa dibuka. Tes `fase_a_*`, `tests/compat_vault.rs` + fixture `vault_kompat`; uji lintas core 0 masalah.
- **Sync Google Drive menggabung snapshot GoShell Linux:** sebelum menimpa `vault.goshell`, core membaca & menggabungkan semua *head* snapshot `goshell-vault-*.goshell` (hanya dibaca). Galat Drive menyertakan alasan dari Google.
- **Perbaikan sync:** `audit_key` dari perangkat lain langsung disimpan; `adopt_remote` menolak vault schema terlalu baru sebelum kunci diganti; pesan `VaultTooNew` menyebut schema dan bahwa vault lokal tidak diubah.

#### v1.3.0 (`versionCode = 130`, 2026-12-11)
- **Schema vault 4 fase B** (sama dengan core Windows 1.3.0 & Linux): `set_db_meta` (`SCHEMA_DB_META`) dan penulisan field Team sinkron — `api_shared_at` dari paket Ketua, `team_set_api_shared`, `pending_removals` oleh Admin, `missing_share_syncs` (`SCHEMA_TEAM_SYNC`) — menaikkan `schema` vault ke 4. Operasi lain tetap menulis ≤ 3. Vault yang sudah bertuliskan 4 ditolak (`VaultTooNew`) oleh Android ≤ 1.1.2, Windows < 0.9.0, dan Linux < 0.8.4.
- Tes `fase_b_*` menggantikan `fase_a_*` (nama sama di ketiga core).

#### v1.3.1 (`versionCode = 131`, 2026-12-12)
- **Penulisan berkas atomik** (mengikuti core Linux): vault disimpan ke berkas sementara bernama unik `<vault>.<uuid>.tmp` (`create_new`, 0600, `sync_all`) lalu di-rename; berkas sementara dihapus bila gagal. Ekspor CSV audit dan known_hosts memakai `write_private_atomic`. Format vault tidak berubah dari 1.3.0.

#### v1.3.2 (`versionCode = 132`, 2026-12-15) — Rilis Terkini
- **Skrinsut terenkripsi** (format `.gsshot` sama dengan Windows): ikon kamera di bilah atas, terminal + teks layar tersaring, galeri (catatan, salin teks, bagikan PNG, hapus, samarkan/potong), laporan sederhana .zip, masa simpan & batas ukuran.
- **Auto-isi sudo untuk sudo-rs** (Ubuntu 25.10+/26.04).
- **Tentang** menampilkan `versionName (versionCode)` dan versi core.

## 10. Pengujian

- **Core:** `cargo test` + `tests/ssh_server.rs` diperluas untuk `ShellSession` (PTY, resize, exit code) dan forward.
- **Android:** unit test Kotlin; instrumented test di emulator terhadap `uji_sshd`; server Nextcloud tiruan `scripts/test-nextcloud-mock.py`.
- **Uji keamanan wajib sebelum rilis:**
  - host baru ditolak tanpa konfirmasi; kunci berubah / konflik antarperangkat ditolak;
  - hostname berbahaya ditolak; OTP/jump host tidak menerima password tujuan;
  - screenshot terblokir; backup (`adb backup`/`bmgr`) tidak berisi data;
  - vault terkunci setelah background/idle; biometrik baru didaftarkan → kunci Keystore tidak berlaku;
  - riwayat perintah tidak menyimpan rahasia; private key tidak bisa ditampilkan/diekspor;
  - audit mendeteksi baris dihapus/diubah.
- **Perangkat uji:** minimal satu HP Android 9–10, satu Android 14+, satu tablet/DeX dengan keyboard fisik.

## 11. Build, Rilis & Supply Chain

- Struktur: `apps/android/` (Gradle, Kotlin), `scripts/build-core-android.ps1` (cargo-ndk → `jniLibs`).
- CI `android.yml`: build core → Gradle → APK/AAB bertanda tangan. Semua `uses:` di-pin ke SHA. Kunci signing di secret repo.
- `SHA256SUMS.txt` + `SHA256SUMS.txt.sig` (Ed25519) seperti Windows.
- Distribusi APK di luar Play Store: pemeriksa pembaruan memakai `verify_release_signature` di core; unduhan hanya dari sumber resmi.

## 12. Risiko

| Risiko | Dampak | Mitigasi |
|---|---|---|
| Lisensi library terminal tidak cocok | Ganti mesin terminal | Diverifikasi di Fase 0 |
| Migrasi rustls mengubah perilaku TLS | Regresi Windows | Uji ulang semua engine DB, termasuk lewat tunnel |
| Vault versi lama membuang field baru | Kehilangan known_hosts | Windows 0.2 wajib sebelum Android (§4.6) |
| Doze/pembatas baterai pabrikan memutus SSH | Sesi putus | Foreground service, panduan pengecualian baterai, reconnect manual |
| Ukuran APK besar (driver DB) | Unduhan berat | DB di fase akhir sebagai feature flag; AAB per ABI |
| `aws-lc-sys` gagal di NDK | Build gagal | Backend `ring` |

## 13. Keputusan Terbuka

| # | Pertanyaan | Status / Keputusan |
|---|---|---|
| T1 | Distribusi: Play Store, APK internal, atau keduanya? | ✅ Keduanya: AAB bertanda tangan untuk Google Play Store + APK rilis untuk instalasi langsung |
| T2 | Package name / application ID | ✅ Diputuskan 2026-11-22: `id.my.elkhair.goshell` |
| T3 | Waktu kunci otomatis bawaan | ✅ 60 dtk background (5 mnt saat membuka dialog eksternal), 5 mnt idle |
| T4 | Perangkat uji nyata | ✅ Diuji di Galaxy Tab A11+ (`SM-X230`, landscape tablet), Galaxy A33 5G (Android 16), dan Galaxy A10s (`SM-A107F`, 32-bit `armeabi-v7a`) |
