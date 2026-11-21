# Kebijakan Privasi GoShell

- GoShell tidak memiliki server dan tidak mengirim telemetri.
- Semua data (host, password, SSH key, snippet, koneksi database) disimpan di perangkat Anda dalam vault
  terenkripsi (Argon2id + XChaCha20-Poly1305). Master password tidak pernah disimpan atau dikirim.
- Bila Anda mengaktifkan sync, salinan vault **terenkripsi** disimpan di penyimpanan milik Anda sendiri:
  - **Nextcloud** (mis. https://gocloud.gorontaloprov.go.id): file `GoShell/vault.goshell`. GoShell hanya memegang
    *app password* yang bisa Anda cabut kapan saja dari Nextcloud → Settings → Security.
  - **Google Drive**: folder tersembunyi aplikasi (`appDataFolder`); izin yang diminta hanya `drive.appdata`,
    `openid`, `email`, dan `profile`.
  Admin server/penyedia hanya melihat data terenkripsi.
- Audit log disimpan terenkripsi hanya di perangkat Anda (`%LOCALAPPDATA%\GoShell\audit`) dan tidak disinkron.
- Koneksi keluar yang dibuat GoShell sendiri: server yang Anda hubungkan, Nextcloud/Google (bila sync aktif), dan
  GitHub API untuk memeriksa pembaruan (hanya bila build resmi mengaktifkan updater).

Rincian teknis: `docs/RANCANGAN.md` §3–§4.
