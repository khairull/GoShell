# Kebijakan Privasi — GoShell untuk Linux

Berlaku sejak **19 Desember 2026** · versi aplikasi **0.8.8** · ID aplikasi `id.my.elkhair.goshell`

Versi yang tayang: <https://elkhair.my.id/kebijakan-privasi/#goshell-linux-macos>
(English: <https://elkhair.my.id/kebijakan-privasi/#en-goshell-linux-macos>). Bila ada perbedaan, halaman web itu yang berlaku.

GoShell tidak punya server akun, tidak memakai analitik, dan tidak mengirim telemetri. Semua data Anda tetap di
perangkat Anda, di server milik Anda, atau di penyimpanan cloud yang Anda pilih sendiri.

## 1. Data yang disimpan di perangkat

| Data | Cara penyimpanan |
|---|---|
| Vault (host, password, SSH key, snippet, koneksi database, API Client, Team) | Satu berkas terenkripsi Argon2id + XChaCha20-Poly1305 di folder data aplikasi (`~/.local/share/id.my.elkhair.goshell` atau `GOSHELL_DATA_DIR`). Folder berizin 0700, berkas vault 0600. |
| Master password | Tidak pernah disimpan. Hanya dipakai di memori untuk menurunkan kunci vault. |
| Buka cepat (opsional) | Kunci vault dibungkus dan disimpan di Secret Service (GNOME Keyring/KWallet lewat `secret-tool`). Hanya dipakai setelah verifikasi Polkit (password akun atau sidik jari). |
| App password Nextcloud dan token Google Drive | Terenkripsi. Kuncinya disimpan di Secret Service, atau di berkas lokal `.device-key.bin` berizin 0600 bila keyring tidak tersedia. |
| Audit log | Terenkripsi dan berantai (perubahan isi terdeteksi), berkas 0600. |
| Rekaman sesi terminal | Terenkripsi dengan kunci vault. |
| Skrinsut (`.gsshot`) | Terenkripsi dengan kunci vault. Teks terminal yang ikut disimpan disaring dari rahasia. Bawaan dihapus otomatis setelah 90 hari atau saat totalnya lewat 1 GB (bisa diubah). |
| Ekspor PNG dan laporan | **Tidak terenkripsi**, disimpan di tempat yang Anda pilih (bawaan `~/Dokumen/GoShell/Laporan`). |

## 2. Koneksi jaringan

- **Server Anda sendiri** — SSH, SFTP, database, port forwarding, dan permintaan API Client hanya menuju alamat yang
  Anda masukkan. Fingerprint host key SHA-256 dikonfirmasi saat pertama terhubung.
- **GoCloud/Nextcloud (opsional)** — hanya vault dan bundle Team dalam bentuk terenkripsi yang diunggah ke Nextcloud
  milik Anda.
- **Google Drive (opsional)** — hanya scope `drive.appdata` (folder data aplikasi tersembunyi), berisi vault terenkripsi.
  GoShell tidak bisa melihat berkas Drive Anda yang lain.
- **Pemeriksaan pembaruan** — aplikasi mengambil `https://goshell.elkhair.my.id/linux/latest-linux.json`, bawaan tiap
  6 jam (bisa 24 jam, 7 hari, atau dimatikan). Hanya manifest dan paket `.deb` yang diunduh, tanpa data pengguna.
  Manifest diverifikasi tanda tangan Ed25519 dan paket diverifikasi SHA-256 sebelum dipasang. Server hosting mencatat
  log akses standar (alamat IP, waktu, jenis klien); log itu tidak dipakai untuk melacak pengguna.
- **Pemasangan pembaruan** — lewat Polkit (`pkexec apt-get`). Tanpa Polkit, atau bila aplikasi tidak dipasang dari
  `.deb`, Anda memasang paketnya sendiri dengan `sudo apt install`.

## 3. Agen AI (opsional)

GoShell dapat membuka Claude Code, Codex, atau Antigravity yang Anda pasang sendiri. Agen hanya melihat nama server,
bukan alamat atau kredensial. Output perintah disaring dari rahasia, setiap perintah menunggu persetujuan Anda, dan
semuanya dicatat di audit lokal. `goshell-bridge` berkomunikasi lewat Unix socket lokal (folder 0700, socket 0600) dan
hanya melayani proses agen yang dibuka GoShell. Data yang dikirim agen ke penyedia AI-nya diatur oleh kebijakan penyedia
tersebut.

## 4. Hak Anda dan penghapusan data

- Hapus vault dari aplikasi, copot paket (`sudo apt remove go-shell`), lalu hapus folder data aplikasi.
- Matikan buka cepat di Pengaturan, atau hapus item GoShell dari Secret Service (mis. Seahorse/KWalletManager).
- Hapus salinan sinkron di Nextcloud atau folder appdata Google Drive, dan cabut akses GoShell dari akun Google atau
  app password Nextcloud.
- Hapus skrinsut, rekaman, ekspor, dan laporan dari galeri atau foldernya.

## 5. Kontak

Pertanyaan privasi: **dev@elkhair.my.id**

---

# Privacy Policy — GoShell for Linux

Effective **19 December 2026** · app version **0.8.8** · application ID `id.my.elkhair.goshell`

Published version: <https://elkhair.my.id/kebijakan-privasi/#en-goshell-linux-macos>. If they differ, the web page
prevails.

GoShell has no account server, no analytics, and sends no telemetry. Your data stays on your device, on your own
servers, or in cloud storage you choose.

## 1. Data stored on the device

| Data | How it is stored |
|---|---|
| Vault (hosts, passwords, SSH keys, snippets, database connections, API Client, Team) | One file encrypted with Argon2id + XChaCha20-Poly1305 in the app data folder (`~/.local/share/id.my.elkhair.goshell` or `GOSHELL_DATA_DIR`). Folder mode 0700, vault file 0600. |
| Master password | Never stored. Used only in memory to derive the vault key. |
| Quick unlock (optional) | The vault key is wrapped and stored in the Secret Service (GNOME Keyring/KWallet via `secret-tool`). Used only after Polkit verification (account password or fingerprint). |
| Nextcloud app password and Google Drive token | Encrypted. The key is kept in the Secret Service, or in a local `.device-key.bin` file with mode 0600 when no keyring is available. |
| Audit log | Encrypted and hash-chained (tampering is detected), file mode 0600. |
| Terminal session recordings | Encrypted with the vault key. |
| Screenshots (`.gsshot`) | Encrypted with the vault key. Captured terminal text is redacted of secrets. By default deleted after 90 days or once the total exceeds 1 GB (configurable). |
| PNG exports and reports | **Not encrypted**, saved where you choose (default `~/Documents/GoShell/Laporan`). |

## 2. Network connections

- **Your own servers** — SSH, SFTP, databases, port forwarding, and API Client requests go only to addresses you enter.
  The SHA-256 host key fingerprint is confirmed on first connection.
- **GoCloud/Nextcloud (optional)** — only the encrypted vault and Team bundles are uploaded to your own Nextcloud.
- **Google Drive (optional)** — `drive.appdata` scope only (hidden app data folder), holding the encrypted vault.
  GoShell cannot see your other Drive files.
- **Update checks** — the app fetches `https://goshell.elkhair.my.id/linux/latest-linux.json`, every 6 hours by default
  (24 hours, 7 days, or off). Only the manifest and the `.deb` package are downloaded; no user data is sent. The
  manifest is verified with an Ed25519 signature and the package with SHA-256 before installation. The hosting server
  keeps standard access logs (IP address, time, client type); they are not used to track users.
- **Installing updates** — through Polkit (`pkexec apt-get`). Without Polkit, or when the app was not installed from the
  `.deb`, you install the package yourself with `sudo apt install`.

## 3. AI agent (optional)

GoShell can launch Claude Code, Codex, or Antigravity that you installed yourself. The agent sees server names only,
never addresses or credentials. Command output is redacted of secrets, every command waits for your approval, and
everything is recorded in the local audit log. `goshell-bridge` talks over a local Unix socket (folder 0700, socket
0600) and only serves agent processes launched by GoShell. What the agent sends to its AI provider is governed by that
provider's policy.

## 4. Your rights and data deletion

- Delete the vault in the app, remove the package (`sudo apt remove go-shell`), then delete the app data folder.
- Turn off quick unlock in Settings, or remove GoShell items from the Secret Service (e.g. Seahorse/KWalletManager).
- Delete synced copies on Nextcloud or in the Google Drive appdata folder, and revoke GoShell's access from your Google
  account or the Nextcloud app password.
- Delete screenshots, recordings, exports, and reports from the gallery or their folders.

## 5. Contact

Privacy questions: **dev@elkhair.my.id**
