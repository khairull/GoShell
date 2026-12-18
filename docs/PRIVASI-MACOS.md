# Kebijakan Privasi — GoShell untuk macOS

Versi web: https://elkhair.my.id/kebijakan-privasi/#goshell-linux-macos (Inggris: `#en-goshell-linux-macos`).
Isi dokumen ini dicocokkan dengan perilaku aplikasi versi 0.8.7 (branch `macos`). Bila kode berubah, perbarui dokumen
ini dan halaman web bersamaan.

---

## Bahasa Indonesia

**Berlaku sejak:** 19 Desember 2026 (versi 0.8.7)
**Aplikasi:** GoShell untuk macOS (`id.my.elkhair.goshell`), aplikasi universal Apple Silicon & Intel, macOS 12 atau
lebih baru, diunduh langsung dari https://goshell.elkhair.my.id/mac/ (tidak lewat App Store)
**Pengembang:** eLKhair Dev · dev@elkhair.my.id · https://elkhair.my.id

### Ringkasan
- GoShell **tidak memiliki server** dan **tidak mengirim telemetri, analitik, maupun laporan crash**.
- Tidak ada iklan, pelacakan, atau penjualan data.
- Semua data Anda disimpan **terenkripsi di Mac Anda sendiri**.
- Sinkronisasi bersifat **opsional** dan hanya ke penyimpanan milik Anda (Nextcloud atau Google Drive); yang dikirim
  hanya salinan vault yang **sudah terenkripsi**.

### 1. Data yang disimpan di Mac
- Host, username, password, SSH key, snippet, koneksi database, koleksi API Client, dan data Team disimpan di
  **vault terenkripsi** (Argon2id + XChaCha20-Poly1305) di folder data aplikasi
  (`~/Library/Application Support/id.my.elkhair.goshell`, izin `0700`).
- **Master password** tidak pernah disimpan dan tidak pernah dikirim. Tanpa master password, isi vault tidak dapat
  dibaca, termasuk oleh pengembang.
- **Buka cepat (opsional):** kunci pembuka vault disimpan di **Keychain** macOS (layanan `id.my.elkhair.goshell`) dan
  hanya dipakai setelah verifikasi **Touch ID atau sandi akun Mac**. Data sidik jari dikelola macOS dan tidak pernah
  diakses GoShell.
- **Kredensial sinkronisasi** (app password Nextcloud, token Google Drive) dan pengaturan sensitif disimpan dalam
  berkas terenkripsi XChaCha20-Poly1305; kuncinya disimpan di Keychain. Bila Keychain tidak tersedia, kuncinya
  disimpan di berkas lokal ber-izin `0600`.
- **Audit log** disimpan terenkripsi hanya di Mac ini, tidak disinkronkan, dan dihapus otomatis setelah 12 bulan.
- **Rekaman sesi terminal** hanya dibuat bila Anda memulainya dari terminal, disimpan terenkripsi di Mac ini, dan
  tersimpan sampai Anda menghapusnya.
- **Skrinsut** (`.gsshot`) disimpan terenkripsi di Mac ini. Teks terminal yang ikut tersimpan disaring dulu dari pola
  rahasia. Bawaannya, skrinsut dihapus otomatis setelah 90 hari atau bila total melebihi 1 GB. Berkas PNG dan laporan
  yang Anda ekspor **tidak terenkripsi** dan menjadi tanggung jawab Anda.
- Vault terkunci otomatis saat aplikasi tidak dipakai sesuai pengaturan, dan bawaannya juga **saat layar Mac
  dikunci** (dapat dimatikan di Pengaturan).

### 2. Izin Keychain setelah pembaruan
GoShell ditandatangani secara mandiri (ad-hoc), bukan lewat Apple Developer Program, dan belum dinotarisasi Apple.
Karena itu, setelah aplikasi diperbarui macOS dapat meminta izin akses Keychain **satu kali**. Izin itu hanya
berlaku untuk item Keychain milik GoShell; pilih **Selalu Izinkan** agar tidak ditanya lagi sampai pembaruan berikutnya.

### 3. Koneksi jaringan yang dibuat GoShell
GoShell hanya terhubung ke:
1. **Server yang Anda tambahkan sendiri** (SSH, SFTP, database, API Client, port forwarding, proxy, jump host, Telnet).
2. **GoCloud/Nextcloud milik Anda**, bila Anda mengaktifkan sinkronisasi atau fitur Team. Yang dikirim hanya vault
   dan bundle Team yang sudah terenkripsi.
3. **Google** (login OAuth di browser dan Google Drive), bila Anda mengaktifkan sinkronisasi Google Drive. Izin yang
   diminta hanya `https://www.googleapis.com/auth/drive.appdata`, yaitu folder data aplikasi tersembunyi
   (`appDataFolder`); GoShell tidak dapat melihat file Google Drive Anda yang lain.
4. **goshell.elkhair.my.id** untuk memeriksa pembaruan (`/mac/latest-macos.json`). Bawaannya setiap 6 jam; dapat
   diubah menjadi 24 jam, 7 hari, atau dimatikan di Pengaturan. Manifest diverifikasi dengan tanda tangan Ed25519 dan
   paket pembaruan dengan SHA-256 sebelum dipasang. Pemeriksaan ini tidak mengirim data vault apa pun; seperti situs
   web lain, hosting mencatat log akses standar (alamat IP, waktu, dan agen pengguna).

Fitur seperti "cek pembaruan paket server" dan "info server" menjalankan perintah di server Anda sendiri; hasilnya
hanya ditampilkan dan disimpan di Mac Anda.

### 4. Data dari Google (bila Google Drive dipakai)
- Token Google disimpan terenkripsi di Mac Anda (kunci di Keychain) dan tidak dikirim ke pihak lain.
- **Kepatuhan Limited Use:** penggunaan dan pemindahan informasi yang diterima dari Google API mematuhi
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), termasuk
  persyaratan Limited Use. Data Google tidak digunakan untuk iklan, tidak dijual, dan tidak dipakai untuk melatih model AI.

### 5. Fitur Team
Fitur Team membagikan aset yang Anda pilih kepada anggota yang Anda undang, melalui Nextcloud Anda, dengan
**enkripsi end-to-end** dan tanda tangan Ed25519. Pengelola Team dapat memilih agar password tidak ikut dibagikan.
Pengembang tidak dapat membaca data Team.

### 6. Agen AI (opsional)
Menu **Agen AI** membuka tab Claude Code, Codex, atau Antigravity yang dapat menjalankan perintah di server Anda.
- CLI agen (`claude`, `codex`, `agy`) adalah **program pihak ketiga** yang Anda pasang dan login sendiri. Percakapan
  dengan agen dikirim CLI itu ke penyedia AI pilihan Anda (Anthropic, OpenAI, atau Google) dan tunduk pada kebijakan
  privasi penyedia tersebut. GoShell tidak mengirim data ke server GoShell (tidak ada server GoShell).
- `goshell-bridge` menghubungkan CLI agen dengan GoShell lewat **Unix socket lokal** (folder `0700`, socket `0600`).
- Agen hanya menerima label, grup, tag, dan OS server (tanpa alamat, username, atau kredensial), serta perintah dan
  output dari tab server yang Anda buka untuk agen. Output disaring dulu: kunci privat, token, kata sandi, dan hash kata
  sandi yang dikenali diganti `***`. Password, SSH key, dan kredensial server tetap di vault.
- **Setiap perintah menunggu persetujuan Anda**, dan aktivitas agen dicatat di audit log lokal.
- Untuk Antigravity, GoShell menambahkan lalu mencabut entri `goshell` di `~/.gemini/config/mcp_config.json`; entri
  lain tidak diubah.
- Pengaturan agen hanya ada di Mac ini dan tidak ikut sinkronisasi atau Team.

### 7. Hak dan kendali Anda
- **Hapus data lokal:** hapus vault dari dalam aplikasi, pindahkan GoShell dari folder Applications ke Tempat Sampah,
  lalu hapus folder `~/Library/Application Support/id.my.elkhair.goshell`.
- **Hapus item Keychain:** matikan buka cepat di Pengaturan, atau hapus item `id.my.elkhair.goshell` lewat aplikasi
  Akses Keychain.
- **Hapus salinan sinkronisasi:** hapus berkas vault dari Nextcloud Anda, atau hapus data aplikasi GoShell dari Google
  Drive (Google Drive → Setelan → Kelola aplikasi).
- **Cabut akses:** cabut *app password* di Nextcloud → Settings → Security, atau cabut akses GoShell di
  https://myaccount.google.com/permissions.
- Karena pengembang tidak menyimpan data Anda, permintaan akses atau penghapusan data cukup dilakukan dari Mac dan akun
  penyimpanan Anda sendiri. Pertanyaan dapat dikirim ke dev@elkhair.my.id.

### 8. Anak-anak
GoShell adalah alat untuk pengguna profesional (administrator sistem dan pengembang) dan tidak ditujukan untuk anak di
bawah 13 tahun.

### 9. Dasar hukum dan perubahan
Kebijakan ini disusun dengan mengacu pada UU Nomor 27 Tahun 2022 tentang Pelindungan Data Pribadi dan Google API
Services User Data Policy. Perubahan kebijakan diumumkan di halaman web di atas dengan memperbarui tanggal berlaku.

---

## English

**Effective date:** December 19, 2026 (version 0.8.7)
**App:** GoShell for macOS (`id.my.elkhair.goshell`), a universal Apple Silicon & Intel app for macOS 12 or later,
downloaded directly from https://goshell.elkhair.my.id/mac/ (not through the App Store)
**Developer:** eLKhair Dev · dev@elkhair.my.id · https://elkhair.my.id

### Summary
- GoShell has **no servers** and sends **no telemetry, analytics, or crash reports**.
- No ads, no tracking, no sale of data.
- All your data is stored **encrypted on your own Mac**.
- Sync is **optional** and only to storage you own (Nextcloud or Google Drive); only an **already-encrypted** copy of
  the vault is uploaded.

### 1. Data stored on your Mac
- Hosts, usernames, passwords, SSH keys, snippets, database connections, API Client collections, and Team data are
  stored in an **encrypted vault** (Argon2id + XChaCha20-Poly1305) in the app data folder
  (`~/Library/Application Support/id.my.elkhair.goshell`, mode `0700`).
- Your **master password** is never stored or transmitted. Without it, nobody, including the developer, can read the
  vault.
- **Quick unlock (optional):** the vault unlock key is kept in the macOS **Keychain** (service `id.my.elkhair.goshell`)
  and is only used after **Touch ID or your Mac account password**. Fingerprint data is handled by macOS and never
  accessed by GoShell.
- **Sync credentials** (Nextcloud app password, Google Drive token) and sensitive settings are stored in files
  encrypted with XChaCha20-Poly1305; the key is kept in the Keychain. If the Keychain is unavailable, the key is kept
  in a local file with mode `0600`.
- The **audit log** is encrypted, kept only on this Mac, never synced, and deleted automatically after 12 months.
- **Terminal session recordings** are created only when you start one from a terminal, stored encrypted on this Mac,
  and kept until you delete them.
- **Screenshots** (`.gsshot`) are stored encrypted on this Mac. Terminal text saved with them is filtered for secret
  patterns first. By default, screenshots are deleted automatically after 90 days or when the total exceeds 1 GB.
  PNG files and reports you export are **not encrypted** and are your responsibility.
- The vault locks automatically after inactivity per your setting and, by default, also **when the Mac screen is
  locked** (can be turned off in Settings).

### 2. Keychain prompt after updates
GoShell is self-signed (ad-hoc), not signed through the Apple Developer Program, and not notarized by Apple. As a
result, macOS may ask **once** after an update for permission to access the Keychain. The permission only covers
GoShell's own Keychain items; choose **Always Allow** so you are not asked again until the next update.

### 3. Network connections
GoShell only connects to:
1. **Servers you add** (SSH, SFTP, databases, API Client, port forwarding, proxies, jump hosts, Telnet).
2. **Your GoCloud/Nextcloud**, if you enable sync or Team. Only the encrypted vault and encrypted Team bundles are sent.
3. **Google** (OAuth sign-in in your browser and Google Drive), if you enable Google Drive sync. The only scope
   requested is `https://www.googleapis.com/auth/drive.appdata`, the hidden application data folder (`appDataFolder`);
   GoShell cannot see your other Google Drive files.
4. **goshell.elkhair.my.id** to check for updates (`/mac/latest-macos.json`). By default every 6 hours; this can be
   changed to 24 hours or 7 days, or turned off, in Settings. The manifest is verified with an Ed25519 signature and the
   update package with SHA-256 before installing. The check sends no vault data; like any website, the host keeps
   standard access logs (IP address, time, and user agent).

Features such as "check server package updates" and "server info" run commands on your own servers; results are only
shown and stored on your Mac.

### 4. Google user data (if Google Drive is used)
- Google tokens are stored encrypted on your Mac (key in the Keychain) and are never shared.
- **Limited Use:** GoShell's use and transfer of information received from Google APIs adheres to the
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including
  the Limited Use requirements. Google data is not used for advertising, not sold, and not used to train AI models.

### 5. Team
Team shares the items you choose with members you invite, through your Nextcloud, with **end-to-end encryption** and
Ed25519 signatures. Team managers can choose not to share passwords. The developer cannot read Team data.

### 6. AI Agents (optional)
The **Agen AI** (AI agents) menu opens Claude Code, Codex, or Antigravity tabs that can run commands on your servers.
- The agent CLIs (`claude`, `codex`, `agy`) are **third-party programs** you install and sign in to yourself. Your
  conversation with an agent is sent by that CLI to the AI provider you chose (Anthropic, OpenAI, or Google) under that
  provider's privacy policy. GoShell sends nothing to any GoShell server (there is none).
- `goshell-bridge` connects the agent CLI to GoShell over a **local Unix socket** (folder `0700`, socket `0600`).
- Agents only receive server labels, groups, tags, and OS (no addresses, usernames, or credentials), plus commands and
  output from the server tabs you open for the agent. Output is filtered first: recognized private keys, tokens,
  passwords, and password hashes are replaced with `***`. Passwords, SSH keys, and server credentials stay in the vault.
- **Every command waits for your approval**, and agent activity is recorded in the local audit log.
- For Antigravity, GoShell adds and later removes a `goshell` entry in `~/.gemini/config/mcp_config.json`; other entries
  are not changed.
- Agent settings stay on this Mac and are never synced or shared with a Team.

### 7. Your rights and controls
- **Delete local data:** delete the vault in the app, move GoShell from Applications to the Trash, then delete
  `~/Library/Application Support/id.my.elkhair.goshell`.
- **Remove Keychain items:** turn off quick unlock in Settings, or delete the `id.my.elkhair.goshell` items in Keychain
  Access.
- **Delete synced copies:** delete the vault file from your Nextcloud, or remove GoShell's app data from Google Drive
  (Settings → Manage apps).
- **Revoke access:** revoke the app password in Nextcloud → Settings → Security, or GoShell's access at
  https://myaccount.google.com/permissions.
- Because the developer holds none of your data, access and deletion are done from your own Mac and storage accounts.
  Questions: dev@elkhair.my.id.

### 8. Children
GoShell is a professional tool for system administrators and developers and is not directed to children under 13.

### 9. Legal basis and changes
This policy follows Indonesia's Personal Data Protection Law (UU No. 27/2022) and the Google API Services User Data
Policy. Changes are announced on the web page above by updating the effective date.
