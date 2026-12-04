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
  Masa simpannya bisa diatur (bawaan 12 bulan) di Akun → Penyimpanan log.
- Rekaman sesi terminal (bila diaktifkan) disimpan **terenkripsi** (`.gslog`) hanya di perangkat Anda dan dihapus
  otomatis sesuai pengaturan (bawaan: lebih tua dari 30 hari, atau bila total melebihi 500 MB). Ekspor ke teks biasa
  hanya terjadi atas permintaan Anda.
- Koneksi keluar yang dibuat GoShell sendiri: server yang Anda hubungkan, dan Nextcloud/Google (bila sync aktif).
  Aplikasi Windows tidak lagi memeriksa pembaruan sendiri (updater di dalam app sudah dihapus).

Rincian teknis: `docs/RANCANGAN.md` §3–§4.
