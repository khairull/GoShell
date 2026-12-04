# GoShell — Rancangan Detail Proyek

> Versi dokumen 0.1 · 2026-11-21 · status: v0.1.0 dalam pengembangan

## 1. Ringkasan

GoShell adalah klien SSH desktop untuk Windows: terminal SSH, SFTP dua panel, klien database
(MySQL/MariaDB, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse), manajemen SSH key,
port forwarding, proxy SOCKS5/HTTP, dan sync vault terenkripsi lewat GoCloud (Nextcloud) dan/atau Google
Drive milik pengguna. Dirancang dengan fokus keamanan dan kebutuhan operasional/CSIRT.
Asal-usul kode & pemberitahuan hak cipta: lihat `LICENSE` dan `NOTICE.md` (wajib dipertahankan, lisensi MIT).

**Tujuan utama v0.1**

1. Menutup 10 temuan keamanan hasil analisis kode asal (§7).
2. Menambah: verifikasi fingerprint host, ganti master password, opsi TLS per koneksi DB,
   audit log + ekspor CSV (§8).
3. Identitas sendiri: nama, logo, bundle/AppId, folder data, format file, OAuth client — tidak ada
   yang bertabrakan dengan aplikasi lain di mesin yang sama.

**Di luar cakupan v0.1:** aplikasi macOS (ditunda sampai tersedia perangkat Mac; core Rust sudah
lintas platform sehingga tinggal membuat UI SwiftUI), Linux, mobile.

## 2. Arsitektur

```
┌────────────────────────────── GoShell.exe (WinUI 3, .NET 9) ──────────────────────────────┐
│ Views (Hosts, Keychain, Forwarding, SFTP, Database, Snippets, Known Hosts, Logs, Audit)   │
│ AppModel ── Cloud (Google OAuth + Drive) ── Settings (settings.json)                       │
│ Terminal: WebView2 + xterm.js  ⇄  ConPTY  ⇄  ssh.exe (OpenSSH Windows)                     │
│   └─ GoShell.exe dipanggil ulang oleh ssh.exe sebagai: askpass │ ProxyCommand              │
├──────────────────────────────── binding C# (UniFFI) ───────────────────────────────────────┤
│ goshell_core.dll (Rust)                                                                    │
│  crypto  vault  keys  ssh(russh)  sftp  proxy  db  server_info  audit  validate            │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

| Jalur | Dipakai untuk | Verifikasi host key |
|---|---|---|
| OpenSSH sistem (`ssh.exe`) | Tab terminal, jump host, agent forwarding, port forwarding | `StrictHostKeyChecking=ask`; prompt konfirmasi ditangani askpass GoShell → dialog fingerprint |
| russh (core) | SFTP, tunnel database, panel info server | Dua tahap: core menolak host belum dikenal dengan `UnknownHostKey{fingerprint}`, app menampilkan dialog, lalu `known_hosts_trust()` dan ulangi |

Keduanya memakai **satu file** `%USERPROFILE%\.ssh\known_hosts`, sehingga host yang sudah
dipercaya di terminal juga dikenali SFTP/DB dan sebaliknya.

## 3. Penyimpanan Data

### 3.1 Lokasi file

| Lokasi | Isi | Enkripsi | Sinkron Drive | Dihapus saat uninstall |
|---|---|---|---|---|
| `%APPDATA%\GoShell\vault.goshell` | Semua data pengguna: host, password, SSH key, snippet, forward, log sesi, koneksi DB | **Ya** (vault, §4) | Ya | Tidak |
| `%LOCALAPPDATA%\GoShell\settings.json` | Preferensi UI (tema, layout, autocomplete, retensi audit) | Tidak (tidak ada rahasia) | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\command-history.json` | Riwayat perintah untuk autocomplete (sudah difilter, §8.5) | Tidak | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\audit\audit-YYYY-MM.log` | Audit log per bulan | **Ya** (per baris, berantai) | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\pending-audit.jsonl` | Antrean kejadian dari proses askpass (host, fingerprint, keputusan — tanpa rahasia), dipindah ke audit log saat app memakai vault | Tidak (sementara) | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\session-keys\<uuid>` | Private key sementara untuk `ssh.exe -i` — **dienkripsi ulang** (OpenSSH bcrypt-pbkdf + AES) dengan passphrase acak sekali pakai yang hanya diberikan broker askpass | Ya; ACL hanya user ini; dihapus saat sesi selesai & saat app start | Tidak | Ya |
| `Dokumen\GoShell Logs\*.gslog` (folder bisa diganti) | Rekaman sesi terminal — AES-256-GCM per potongan, kunci per file = HMAC(kunci rekaman dari vault, fileId); rotasi per ukuran (`-partN`), hapus otomatis per umur & total ukuran (Akun → Penyimpanan log) | Ya | Tidak | Ya |
| `%LOCALAPPDATA%\GoShell\settings.json` (tambahan) | `ui.sidebarCollapsed`, `hosts.statusPing`, `hosts.statusTcp`, `hosts.icon`, `hosts.autoOsTag`, `hosts.grouping`, `sync.providers` (mis. `nextcloud,google`) | Tidak (bukan rahasia) | Tidak | Tidak |
| Vault: `Host.icon`, `Host.os` | Ikon per host (gambar ≤ 96 KB sebagai data URL PNG/JPEG) & OS terdeteksi | Ya | Ya | — |
| Vault: `known_hosts` (skema 2) | Kunci host tepercaya, ikut sync antar perangkat; konflik ditandai | Ya | Ya | — |
| `%LOCALAPPDATA%\GoShell\known_hosts` (+ `.exported`) | Ekspor known_hosts vault untuk `ssh.exe -o UserKnownHostsFile=`; baris baru dari ssh.exe diimpor kembali ke vault | Tidak (kunci publik) | Tidak | Tidak |
| Named pipe `goshell-askpass-<pid>-<acak>` | Broker askpass: ssh.exe/askpass meminta password/passphrase/password proxy dengan token per sesi; rahasia tidak pernah ada di environment proses ssh | — (hanya user ini, `CurrentUserOnly`) | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\WebView2\` | Profil WebView2 terminal | — | Tidak | Tidak |
| `%LOCALAPPDATA%\GoShell\error.log` | Crash log (tanpa rahasia) | Tidak | Tidak | Tidak |
| `%USERPROFILE%\.ssh\known_hosts` | Kunci host tepercaya (format OpenSSH, dipakai bersama `ssh.exe`) | Tidak (publik) | Tidak | Tidak |
| Windows Credential Manager `GoShell/vault-key` | Kunci vault **terbungkus** (`GSH2`, AES-256-GCM) untuk buka dengan Windows Hello; kunci bungkus hanya bisa dibentuk dari tanda tangan kunci Windows Hello `GoShell vault` (TPM) setelah verifikasi PIN/biometrik | Ya + DPAPI | Tidak | Tidak |
| Windows Credential Manager `GoShell/google-refresh-token` | Refresh token Google | DPAPI | Tidak | Tidak |
| Windows Credential Manager `GoShell/nextcloud` | Server, login name, **app password** Nextcloud (Login Flow v2; bisa dicabut dari Nextcloud → Settings → Security) | DPAPI | Tidak | Tidak |
| Nextcloud `Files/GoShell/vault.goshell` (bawaan https://gocloud.gorontaloprov.go.id) | Salinan blob vault terenkripsi apa adanya; unggahan memakai If-Match (ETag) agar tidak menimpa perubahan perangkat lain | Ya | — | — |
| Google Drive `appDataFolder/vault.goshell` | Salinan blob vault terenkripsi apa adanya | Ya | — | — |
| Registry `HKCU\Software\Classes\<skema OAuth>` | Handler URL redirect login Google (hanya bila client ID diisi) | — | — | Ya |

Prinsip: **semua rahasia hanya berada di dalam vault terenkripsi atau penyimpanan OS yang
dilindungi DPAPI.** File di luar vault tidak boleh berisi password, key, token, atau isi query.

### 3.2 Format file vault (`vault.goshell`, versi 2)

```
offset  ukuran  isi
0       4       magic  "GOSH"
4       1       versi  = 2
5       4       argon2 m_cost (KiB, u32 LE)     ┐
9       4       argon2 t_cost (u32 LE)          │ parameter KDF disimpan di header,
13      4       argon2 p_cost (u32 LE)          ┘ sehingga bisa dinaikkan tanpa ganti format
17      16      salt acak
33      24      nonce XChaCha20 acak (baru setiap kali disimpan)
57      ...     ciphertext + tag Poly1305 (16 byte)
AAD = byte 0..33 (seluruh header) → header tidak bisa diubah tanpa terdeteksi
```

- KDF default: **Argon2id m=64 MiB, t=3, p=1** (≈0,3–0,5 detik). Batas bawah yang diterima saat
  membuka: m ≥ 19 MiB, t ≥ 2 (mencegah file "dilemahkan").
- Plaintext = JSON `VaultData` (§3.3). Penulisan atomik: `vault.goshell.tmp` → rename.
- Magic & versi khusus GoShell (`GOSH` v2); file vault format lain tidak dibuka.

### 3.3 Skema `VaultData`

| Koleksi | Record | Field penting | Catatan |
|---|---|---|---|
| `hosts` | `Host` | hostname, port, username, auth, password, key_id, jump_host_id, proxy, env, tags, color | Divalidasi `validate_host()` sebelum disimpan (§7 #4/#5) |
| `keys` | `SshKey` | key_type, public_key, private_key, passphrase, fingerprint | Ed25519 dibuat di core; impor OpenSSH |
| `snippets` | `Snippet` | label, command | |
| `forwards` | `PortForward` | kind (L/R/D), bind, dest | |
| `logs` | `SessionLog` | host, mulai, selesai, exit code | Maks 500 entri; ringkas, bukan audit |
| `databases` | `DbConnection` | engine, host, port, user, password, database, **tls, tls_verify, tls_ca_pem**, ssh_host_id | Field TLS baru, §8.3 |
| `account_email` | — | email Google | |
| `audit_key` | — | 32 byte acak | Kunci enkripsi audit log; tidak berubah saat ganti master password |

Setiap record punya `id` (UUID v4), `updated_at` (epoch ms), dan `deleted` (tombstone) untuk merge.
Field baru selalu `#[serde(default)]` agar vault lama tetap terbaca.

### 3.4 Format audit log

Satu file per bulan, satu baris per kejadian:

```
<hex(nonce 24 byte)>.<hex(ciphertext AEAD)>
plaintext = {"seq":42,"ts":1763700000000,"kind":"sftp.download","target":"root@10.0.0.5:22",
             "detail":"/var/log/auth.log → D:\\kasus\\auth.log","ok":true,"device":"LAPTOP-CSIRT"}
kunci     = audit_key (dari vault)
AAD       = SHA-256(baris sebelumnya)  — baris pertama: SHA-256("goshell-audit-v1:" + nama file)
```

- Rantai AAD membuat **pengubahan, penghapusan, atau penukaran urutan baris** gagal didekripsi
  dan terdeteksi saat verifikasi. Keterbatasan: pemotongan baris paling akhir tidak terdeteksi
  (dicatat sebagai risiko sisa).
- Isi (host, path, potongan SQL) terenkripsi sehingga file audit aman disalin untuk arsip.
- Retensi default 12 bulan (dapat diatur); file lebih lama dihapus saat app start.

## 4. Kriptografi & Manajemen Kunci

```
master password ──Argon2id(salt, params)──► vault key (32 B) ──XChaCha20-Poly1305──► vault.goshell
                                                 │
                                                 ├─► dibungkus AES-GCM ← SHA-256(tanda tangan Hello/TPM) → Credential Manager
                                                 └─► membuka VaultData.audit_key (32 B acak) ──► audit log
```

- Master password tidak pernah disimpan atau dikirim. Minimal 10 karakter (naik dari 8).
- Kunci di memori dibungkus `Zeroizing` dan dihapus saat vault dikunci/objek dilepas.
- **Ganti master password** (§8.2) membuat salt baru dan kunci baru; `audit_key` ikut pindah
  karena tersimpan di dalam vault, sehingga audit log lama tetap terbaca.
- Sync Drive hanya memindahkan blob terenkripsi. Merge memverifikasi tag AEAD sebelum memakai data.

## 5. Model Ancaman (ringkas)

| Ancaman | Kontrol |
|---|---|
| MITM pada SSH | known_hosts + dialog fingerprint; sertifikat host di-pin seperti kunci biasa; kunci berubah = tolak |
| MITM pada database | TLS dengan validasi sertifikat secara default; CA kustom per koneksi |
| Server SFTP jahat | Nama file divalidasi; hasil download tidak bisa keluar dari folder tujuan |
| Data host berbahaya (vault dari orang lain/impor) | `validate_host()`; `--` sebelum tujuan ssh; parameter proxy lewat environment |
| Pencurian file vault / akun Drive | Argon2id + AEAD; tanpa master password data tidak terbaca |
| Penyalahgunaan di perangkat sendiri | Audit log terenkripsi & berantai, ekspor CSV untuk investigasi |
| Rilis palsu / supply chain | Checksum SHA-256 per rilis, verifikasi di updater, Actions di-pin ke SHA, rencana code signing |

Di luar model: malware dengan hak user yang sama saat vault terbuka (bisa membaca memori proses).

## 6. Alur Utama

**Membuka app:** vault ada? → minta master password / Windows Hello → `Vault::unlock` →
`enable_audit()` → (bila login Google) tarik & merge salinan Drive → tampilkan Hosts.

**Konek terminal:** `validate_host` → susun argumen `ssh.exe ... -- <host>` → ssh meminta
konfirmasi host baru lewat askpass → dialog fingerprint → ssh meminta password →
askpass menjawab **hanya** prompt milik `user@host` tujuan → audit `ssh.session`.

**SFTP / DB lewat tunnel:** `SftpClient::connect` → `UnknownHostKey`? → dialog → `known_hosts_trust`
→ ulangi → audit `ssh.connect`, `sftp.*` / `db.*`.

## 7. Perbaikan Keamanan (dari analisis kode asal)

| # | Temuan pada kode asal | Perbaikan di GoShell | Lokasi |
|---|---|---|---|
| 1 | Sertifikat host SSH diterima tanpa validasi | Kunci publik di dalam sertifikat diperlakukan seperti host key biasa (pin via known_hosts) | `core/src/ssh.rs` |
| 2 | Path traversal saat download folder SFTP | `safe_name()` menolak `/ \ :`, `..`, nama kosong, nama perangkat Windows; path akhir dicek tetap di bawah folder tujuan | `core/src/sftp.rs` |
| 3 | TLS DB tanpa validasi sertifikat | Validasi default; `tls_verify=false` hanya bila dipilih eksplisit; `tls_ca_pem` untuk CA internal; tanpa fallback diam-diam ke plaintext | `core/src/db.rs` |
| 4 | Argument injection lewat hostname | `validate_host()` di core (menolak awalan `-`, spasi, karakter kontrol & shell); `--` sebelum tujuan | `core/src/validate.rs`, `SshCommand.cs` |
| 5 | Injeksi lewat `ProxyCommand` | Host/port/kredensial proxy lewat environment; `ProxyCommand` hanya `"<exe>" --goshell-proxy %h %p` | `SshCommand.cs`, `Program.cs` |
| 6 | Error baca known_hosts = host diterima | Hanya "file tidak ada" yang dianggap host baru, dan host baru **tidak pernah** diterima otomatis | `core/src/ssh.rs` |
| 7 | Password terkirim ke jump host / prompt OTP | Askpass hanya menjawab prompt yang cocok **utuh** (`user@host's password:` / `(user@host) Password:` / `Enter passphrase for key '<file sesi>':`), sehingga server tidak bisa menyisipkan nama host lain ke teks prompt; keyboard-interactive core hanya menjawab prompt password | `Program.cs`, `core/src/ssh.rs` |
| 8 | OAuth macOS tanpa `state` | N/A (macOS ditunda); versi Windows sudah memakai `state` + PKCE | — |
| 9 | Rilis tanpa tanda tangan, updater tanpa verifikasi | Updater **nonaktif** kecuali build diberi repo resmi + kunci publik Ed25519; `SHA256SUMS.txt` wajib bertanda tangan (`SHA256SUMS.txt.sig`, `ssh-keygen -Y sign -n goshell-release`) dan diverifikasi di core sebelum hash installer dicocokkan; unduhan hanya dari github.com; Actions di-pin SHA | `release.yml`, `Cloud.cs`, `core/src/release.rs` |
| 10 | Riwayat perintah menyimpan secret | Filter pola rahasia (`-p…`, `password=`, `token`, `*_KEY=` …); perintah diawali spasi tidak disimpan; opsi matikan riwayat | `term.js` |

Tambahan: minimal master password 10 karakter, zeroize kunci, Google OAuth client milik GoShell
sendiri, tanpa halaman donasi maupun data kontak pribadi pihak lain.

## 8. Fitur Baru

### 8.1 Dialog verifikasi fingerprint host
- Tampil saat host belum dikenal: nama host, port, algoritma, fingerprint **SHA256**, dan sumber
  (terminal / SFTP / DB). Tombol: *Percayai & lanjutkan*, *Batal*.
- Kunci berubah: dialog merah tanpa tombol lanjut; arahkan ke halaman Known Hosts untuk menghapus
  entri lama setelah diverifikasi lewat jalur lain.
- Core API: `CoreError::UnknownHostKey { host, port, algorithm, fingerprint, key_line }`,
  `known_hosts_trust(host, port, key_line)`, `known_hosts_lookup(host, port)`.
- Audit: `hostkey.trusted`, `hostkey.rejected`, `hostkey.changed`.

### 8.2 Ganti master password
- `Vault::change_password(old, new)`: verifikasi password lama, salt & kunci baru, simpan atomik.
- Setelah berhasil app: (1) memperbarui kunci Windows Hello bila aktif, (2) mengunggah vault baru
  ke Drive.
- Perangkat lain akan mendapat `KeyMismatch` saat sync → app meminta master password baru →
  `Vault::adopt_remote(blob, password)` membuka salinan Drive, menggabungkan data lokal, lalu
  memakai kunci/salt baru.
- Audit: `vault.password_changed`.

### 8.3 Opsi TLS per koneksi database
| Field | Default | Arti |
|---|---|---|
| `tls` | false | Pakai TLS. `false` = koneksi biasa (tanpa percobaan TLS diam-diam) |
| `tls_verify` | true | Validasi rantai sertifikat & nama host |
| `tls_ca_pem` | kosong | CA tambahan (PEM) untuk server dengan CA internal |

| Engine | Verifikasi | CA kustom | Lewat tunnel SSH |
|---|---|---|---|
| PostgreSQL | native-tls | ya | nama host asli dipakai untuk TLS, koneksi ke 127.0.0.1 (`hostaddr`) |
| MySQL/MariaDB | ya | ya | rantai diverifikasi, nama host dilewati (alamat tunnel lokal) |
| SQL Server | ya | ya (file sementara) | nama host asli untuk TLS, TCP ke tunnel |
| ClickHouse (HTTP) | ya | ya | `resolve()` nama host asli ke tunnel |
| MongoDB | ya | ya (`tlsCAFile`) | `tlsAllowInvalidHostnames` |
| Redis | ya | belum | verifikasi tidak bisa lewat tunnel → pengguna harus mematikan `tls_verify` |

UI menampilkan peringatan kuning bila `tls_verify` dimatikan.

### 8.4 Audit log & ekspor
- Kejadian yang dicatat:
  - core: `vault.unlock`, `vault.password_changed`, `key.generate|import|delete`, `host.delete`,
    `ssh.connect`, `hostkey.*`, `sftp.upload|download|remove|rename|chmod|mkdir`, `db.connect`, `db.query`
  - app: `ssh.session.start|end`, `forward.start|stop`, `sync.push|pull`, `audit.export`
- Query DB dicatat maksimal 1.000 karakter; password tidak pernah dicatat.
- Halaman **Audit**: filter rentang tanggal & jenis, status integritas rantai, tombol **Ekspor CSV**
  (`waktu,perangkat,jenis,target,detail,hasil`, UTF-8 dengan BOM agar terbaca Excel).
- Core API: `Vault::enable_audit(dir, retention_months)`, `Vault::audit(kind, target, detail, ok)`,
  `Vault::audit_entries(from_ms, to_ms)`, `Vault::audit_export_csv(path, from_ms, to_ms)`.

### 8.5 Riwayat perintah lebih aman
Lihat §7 #10. Pengaturan `terminal.history` (aktif/nonaktif) dan tombol hapus riwayat.

## 9a. Sync Nextcloud

- Login: **Nextcloud Login Flow v2** — GoShell membuka halaman login server di browser (2FA berjalan seperti biasa),
  lalu menerima *app password* khusus. Password akun tidak pernah masuk ke GoShell.
- Server wajib HTTPS; halaman login & endpoint polling harus berada di server yang sama (cegah pengalihan ke situs lain).
- Penyimpanan: WebDAV `remote.php/dav/files/<user>/GoShell/vault.goshell`. Yang diunggah hanya vault terenkripsi.
- Konflik: `PUT` dengan `If-Match: <ETag>` (atau `If-None-Match: *` untuk file baru). Bila server berubah, unggahan
  ditolak (412) dan sync diulang (gabung dulu, baru unggah).
- Putuskan: `DELETE /ocs/v2.php/core/apppassword` (cabut app password di server) lalu hapus dari Credential Manager.
- Diuji terhadap server tiruan `scripts/test-nextcloud-mock.py` (login, unggah, pulihkan di perangkat baru, cabut).

## 9b. Fitur Team (v0.2.2 — Nextcloud, Google menyusul)

- **Peran:** akun pembuat team = **Master**; akun yang diundang = **Member**. Satu team = satu penyedia (v0.2.2 mendukung GoCloud/Nextcloud lewat OCS Share API; Google Drive menyusul karena scope `drive.appdata` tidak dapat dibagikan).
- **Kriptografi:**
  - Tiap akun memiliki identitas kriptografi **Ed25519** (tanda tangan) + **X25519** (pembungkus kunci) di dalam vault pribadi.
  - Data team (`data.goshell`) dan usulan member (`member.goshell`) dienkripsi memakai **team key** 32 byte acak (XChaCha20-Poly1305, ber-epoch) dan ditandatangani Ed25519 pengirimnya. Server Nextcloud tidak dapat membaca maupun memalsukan isi team.
  - Undangan memakai **kode sekali pakai** 12 karakter (Argon2id + XChaCha20-Poly1305) yang disampaikan di luar aplikasi. Member membuktikan kepemilikan kode lewat HMAC-SHA256 + tanda tangan Ed25519 di `join.json`, lalu master membungkus kunci team dengan sealed box X25519.
- **Data yang dibagikan:** Host, SSH Key, Snippet, Port Forward, dan Database. **`known_hosts` (fingerprint server) tidak pernah dibagikan** — setiap member tetap memverifikasi fingerprint server sendiri.
- **Opsi tanpa rahasia (`strip_secrets`):** master dapat menandai item team tertentu tanpa rahasia sehingga password/private key dikosongkan saat dibagikan; member mengisi kredensial lokal sendiri (dipertahankan saat sync team).
- **Usulan member & review master:** member memilih per item pribadi (`Pribadi` atau `Usulkan ke team`). Master meninjau setiap usulan dan memilih **Integrasikan** (pindah ke data team, tersebar ke semua member) atau **Biarkan milik member** (tetap terlihat baca-saja di daftar Data Member).
- **Pencabutan akses:** mengeluarkan member mencabut share OCS, menghapus kunci/undangan member, merotasi team key (`epoch + 1`) untuk member tersisa, dan menampilkan daftar kredensial terpapar yang disarankan untuk diganti.
- **Skema vault:** `VAULT_SCHEMA = 3`. Audit: `team.create|invite|join|integrate|keep_member|remove|leave|dissolve|key_rotate`.

## 9. Sync Google Drive — konfigurasi

GoShell memakai OAuth client miliknya sendiri. Untuk mengaktifkan sync Google:
1. Google Cloud Console → buat project → aktifkan *Google Drive API*.
2. OAuth consent screen (External/Internal) dengan scope `openid email profile drive.appdata`.
3. Buat OAuth Client ID tipe **iOS** (dipakai sebagai installed app dengan skema URL
   `com.googleusercontent.apps.<id>`).
4. Isi `Config.GoogleClientID` (`apps/windows/GoShell/Core/Support.cs`) dan build installer dengan
   `/DOAuthScheme=com.googleusercontent.apps.<id>`.
Bila kosong, tombol login Google menampilkan pesan bahwa sync belum dikonfigurasi; app tetap
berfungsi penuh secara lokal.

## 10. Build, Rilis & Supply Chain

- Core: `cargo test` (unit) + `scripts/test-sftp.sh`, `scripts/test-db.sh` (Docker) untuk integrasi.
- Windows: `scripts/build-core-windows.ps1` → `scripts/build-windows-installer.ps1`.
  Prasyarat: Rust, .NET 9 SDK, VS Build Tools (C++ & Clang), Inno Setup 6.
- CI `release.yml`: build x64 & ARM64, hasilkan `SHA256SUMS.txt`, tandatangani menjadi `SHA256SUMS.txt.sig`,
  unggah ke GitHub Release. Semua `uses:` di-pin ke commit SHA.
- **Updater di dalam aplikasi Windows sudah dihapus** (Desember 2026): tidak ada lagi pemeriksaan GitHub API, unduhan
  installer, maupun parameter build `-p:UpdateRepo` / `-p:UpdatePublicKey`. Versi Store diperbarui oleh Microsoft Store;
  versi installer diperbarui dengan mengunduh installer terbaru secara manual. Fungsi core `verify_release_signature`
  tetap ada (dipakai bersama platform lain).
- Menyiapkan kunci rilis (sekali, simpan private key di tempat aman):
  `ssh-keygen -t ed25519 -C goshell-release -f goshell-release` → isi private key ke secret repo
  `GOSHELL_RELEASE_SIGNING_KEY`, isi `.pub` ke variabel repo `GOSHELL_UPDATE_PUBKEY`.
- App menerima rilis hanya bila tanda tangan `SHA256SUMS.txt` valid untuk kunci yang tertanam (uji: `core/tests/release_sig.rs`
  memakai tanda tangan `ssh-keygen` asli). Code signing (Authenticode) ditambahkan saat sertifikat tersedia.

## 11. Roadmap

| Versi | Isi |
|---|---|
| 0.1 | Rebrand, perbaikan keamanan #1–#10, 4 fitur baru, Windows x64/ARM64 |
| 0.2 | Kebijakan organisasi (mis. paksa `tls_verify`), kunci otomatis saat idle |
| 0.3 | Aplikasi macOS (SwiftUI) memakai core yang sama |
| later | Dukungan `@cert-authority` penuh, FIDO2/`sk-` key |

## 12. Status Implementasi

Lihat `docs/STATUS.md` — diperbarui setiap perubahan besar.
