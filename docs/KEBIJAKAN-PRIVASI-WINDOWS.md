# Bahan halaman web: Kebijakan Privasi GoShell untuk Windows

Catatan untuk dimasukkan ke https://elkhair.my.id/kebijakan-privasi (tab GoShell). Teks di bawah garis siap dipakai,
dalam Bahasa Indonesia dan Inggris. Isinya disusun dari perilaku aplikasi versi 0.7.7 (lihat juga `docs/PRIVASI.md`).

Saran penempatan di halaman yang sudah ada:
- Pada tabel "Perbandingan Privasi per Aplikasi", ubah baris GoShell agar mencakup Windows, mis.
  **GoShell (Android `id.my.elkhair.goshell` · Windows "GoShell SSH Client", Microsoft Store ID `9NLMVVDMN0VZ`)**.
- Ganti kalimat pembuka "berlaku untuk aplikasi mobile resmi" menjadi "berlaku untuk aplikasi resmi (Android dan Windows)".
- Bagian "Data yang Tidak Pernah Dikumpulkan" menyebut biometrik dikelola Android; tambahkan "atau Windows Hello".
- Tambahkan bagian khusus di bawah ini pada tab GoShell.

---

## Kebijakan Privasi — GoShell untuk Windows

**Berlaku sejak:** 28 November 2026
**Aplikasi:** GoShell SSH Client untuk Windows (Microsoft Store, ID `9NLMVVDMN0VZ`) dan installer GoShell untuk Windows
**Pengembang:** eLKhair Dev · dev@elkhair.my.id · https://elkhair.my.id

### Ringkasan
- GoShell **tidak memiliki server** dan **tidak mengirim telemetri, analitik, maupun laporan crash**.
- Tidak ada iklan, pelacakan, atau penjualan data.
- Semua data Anda disimpan **terenkripsi di perangkat Anda sendiri**.
- Sinkronisasi bersifat **opsional** dan hanya ke penyimpanan milik Anda (Nextcloud atau Google Drive); yang dikirim
  hanya salinan vault yang **sudah terenkripsi**.

### 1. Data yang disimpan di perangkat
GoShell menyimpan data berikut di dalam **vault terenkripsi** (Argon2id + XChaCha20-Poly1305):
daftar host/server, username, password, SSH key, snippet perintah, koneksi database, koleksi API client, dan data Team.

- **Master password** tidak pernah disimpan dan tidak pernah dikirim ke mana pun. Tanpa master password, isi vault
  tidak dapat dibaca, termasuk oleh pengembang.
- **Windows Hello (opsional):** bila diaktifkan, kunci vault dibungkus dengan kunci Windows Hello di perangkat (TPM).
  Data PIN, wajah, atau sidik jari dikelola sepenuhnya oleh Windows dan tidak pernah diakses GoShell.
- **Audit log** (catatan aktivitas di aplikasi) disimpan terenkripsi hanya di perangkat, tidak disinkronkan, dan dihapus
  otomatis sesuai pengaturan (bawaan 12 bulan).
- **Rekaman sesi terminal** hanya dibuat bila Anda mengaktifkannya, disimpan terenkripsi di perangkat, dan dihapus
  otomatis (bawaan: lebih dari 30 hari atau total di atas 500 MB).
- Pengaturan aplikasi, riwayat perintah lokal, dan cache disimpan di folder data aplikasi di perangkat Anda.
- Saat menyalin password, GoShell mencegah password masuk ke riwayat clipboard Windows dan menghapusnya otomatis.

### 2. Koneksi jaringan yang dibuat GoShell
GoShell hanya terhubung ke:
1. **Server yang Anda tambahkan sendiri** (SSH, SFTP, database, API, port forwarding, proxy, jump host).
2. **GoCloud/Nextcloud milik Anda**, bila Anda mengaktifkan sinkronisasi atau fitur Team.
3. **Google** (login dan Google Drive), bila Anda mengaktifkan sinkronisasi Google Drive.
4. Versi installer saja: **GitHub** untuk memeriksa pembaruan, hanya bila fitur pembaruan diaktifkan pada build resmi.
   Versi Microsoft Store tidak memeriksa pembaruan sendiri; pembaruan diatur oleh Microsoft Store.

Fitur seperti "cek pembaruan paket server" dan "info server" menjalankan perintah di server Anda sendiri; hasilnya
hanya ditampilkan dan disimpan di perangkat Anda. Status VPN dibaca secara lokal dan tidak dikirim ke mana pun.

### 3. Sinkronisasi opsional
- **GoCloud/Nextcloud:** salinan vault terenkripsi disimpan sebagai file di akun Nextcloud Anda. GoShell hanya memegang
  *app password* yang dapat Anda cabut kapan saja dari Nextcloud → Settings → Security.
- **Google Drive:** salinan vault terenkripsi disimpan di folder data aplikasi tersembunyi (`appDataFolder`) milik akun
  Google Anda. GoShell tidak dapat melihat file Google Drive Anda yang lain.
- Pengelola server Nextcloud maupun Google hanya dapat melihat data yang terenkripsi.

### 4. Data dari Google (bila login Google digunakan)
- Izin yang diminta hanya: `openid`, `email`, `profile`, dan `https://www.googleapis.com/auth/drive.appdata`.
- Email, nama, dan foto profil hanya dipakai untuk menampilkan akun yang sedang tersambung di aplikasi.
- Token akses disimpan di Windows Credential Manager pada perangkat Anda dan tidak dikirim ke pihak lain.
- **Kepatuhan Limited Use:** penggunaan dan pemindahan informasi yang diterima dari Google API mematuhi
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), termasuk
  persyaratan Limited Use. Data Google tidak digunakan untuk iklan, tidak dijual, dan tidak dipakai untuk melatih model AI.

### 5. Fitur Team
Fitur Team membagikan data host yang Anda pilih kepada anggota yang Anda undang, melalui Nextcloud Anda, dengan
**enkripsi end-to-end**. Pengelola Team dapat memilih agar password tidak ikut dibagikan. Pengembang tidak dapat
membaca data Team.

### 6. Microsoft Store
Bila Anda memasang GoShell dari Microsoft Store, Microsoft dapat mengumpulkan data terkait pemasangan dan penggunaan
Store sesuai [Pernyataan Privasi Microsoft](https://privacy.microsoft.com/). Data tersebut dikelola Microsoft, bukan
oleh GoShell. Pengembang hanya menerima statistik agregat (mis. jumlah unduhan) dari Partner Center.

### 7. Hak dan kendali Anda
- **Hapus data lokal:** hapus vault dari dalam aplikasi atau copot (uninstall) aplikasi.
- **Hapus salinan sinkronisasi:** hapus file vault dari Nextcloud Anda, atau hapus data aplikasi GoShell dari Google
  Drive (Google Drive → Setelan → Kelola aplikasi).
- **Cabut akses:** cabut *app password* di Nextcloud, atau cabut akses GoShell di https://myaccount.google.com/permissions.
- Karena pengembang tidak menyimpan data Anda, permintaan akses atau penghapusan data cukup dilakukan dari perangkat
  dan akun penyimpanan Anda sendiri. Pertanyaan dapat dikirim ke dev@elkhair.my.id.

### 8. Anak-anak
GoShell adalah alat untuk pengguna dewasa/profesional (administrator sistem dan pengembang) dan tidak ditujukan untuk
anak di bawah 13 tahun.

### 9. Dasar hukum dan perubahan
Kebijakan ini disusun dengan mengacu pada UU Nomor 27 Tahun 2022 tentang Pelindungan Data Pribadi, kebijakan Microsoft
Store, dan Google API Services User Data Policy. Perubahan kebijakan akan diumumkan di halaman ini dengan memperbarui
tanggal berlaku.

---

## Privacy Policy — GoShell for Windows

**Effective date:** November 28, 2026
**App:** GoShell SSH Client for Windows (Microsoft Store ID `9NLMVVDMN0VZ`) and the GoShell Windows installer
**Developer:** eLKhair Dev · dev@elkhair.my.id · https://elkhair.my.id

### Summary
- GoShell has **no servers** and sends **no telemetry, analytics, or crash reports**.
- No ads, no tracking, no sale of data.
- All your data is stored **encrypted on your own device**.
- Sync is **optional** and only to storage you own (Nextcloud or Google Drive); only an **already-encrypted** copy of
  the vault is uploaded.

### 1. Data stored on your device
Hosts, usernames, passwords, SSH keys, snippets, database connections, API client collections, and Team data are
stored in an **encrypted vault** (Argon2id + XChaCha20-Poly1305).
- Your **master password** is never stored or transmitted. Without it, nobody — including the developer — can read
  the vault.
- **Windows Hello (optional):** the vault key is wrapped with a Windows Hello key on your device (TPM). PIN, face, and
  fingerprint data are handled entirely by Windows and never accessed by GoShell.
- The **audit log** is encrypted, kept only on your device, never synced, and deleted automatically per your setting
  (default 12 months).
- **Terminal session recordings** are created only if you enable them, stored encrypted on your device, and deleted
  automatically (default: older than 30 days or over 500 MB in total).
- Copied passwords are excluded from Windows clipboard history and cleared automatically.

### 2. Network connections
GoShell only connects to: (1) **servers you add** (SSH, SFTP, databases, APIs, port forwarding, proxies, jump hosts);
(2) **your GoCloud/Nextcloud**, if you enable sync or Team; (3) **Google** (sign-in and Google Drive), if you enable
Google Drive sync; (4) installer version only: **GitHub** to check for updates, if the official build enables the
updater. The Microsoft Store version does not check for updates itself; updates are handled by the Microsoft Store.

### 3. Optional sync
- **GoCloud/Nextcloud:** an encrypted copy of the vault is stored as a file in your Nextcloud account. GoShell only
  holds an *app password* that you can revoke at any time in Nextcloud → Settings → Security.
- **Google Drive:** an encrypted copy of the vault is stored in the hidden application data folder (`appDataFolder`)
  of your Google account. GoShell cannot see your other Google Drive files.

### 4. Google user data
- Requested scopes: `openid`, `email`, `profile`, and `https://www.googleapis.com/auth/drive.appdata` only.
- Email, name, and profile picture are used only to show the connected account inside the app.
- Tokens are stored in Windows Credential Manager on your device and are never shared.
- **Limited Use:** GoShell's use and transfer of information received from Google APIs adheres to the
  [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including
  the Limited Use requirements. Google data is not used for advertising, not sold, and not used to train AI models.

### 5. Team
Team shares the hosts you choose with members you invite, through your Nextcloud, with **end-to-end encryption**.
Team managers can choose not to share passwords. The developer cannot read Team data.

### 6. Microsoft Store
If you install GoShell from the Microsoft Store, Microsoft may collect installation and Store usage data under the
[Microsoft Privacy Statement](https://privacy.microsoft.com/). The developer only receives aggregate statistics
(e.g. download counts) from Partner Center.

### 7. Your rights and controls
Delete the vault in the app or uninstall the app; delete the vault file from your Nextcloud or remove GoShell's app
data from Google Drive (Settings → Manage apps); revoke the Nextcloud app password or GoShell's access at
https://myaccount.google.com/permissions. Questions: dev@elkhair.my.id.

### 8. Children
GoShell is a professional tool for system administrators and developers and is not directed to children under 13.

### 9. Legal basis and changes
This policy follows Indonesia's Personal Data Protection Law (UU No. 27/2022), Microsoft Store policies, and the Google
API Services User Data Policy. Changes will be announced on this page with an updated effective date.
