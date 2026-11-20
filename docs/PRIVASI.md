# Kebijakan Privasi GoShell

- GoShell tidak memiliki server dan tidak mengirim telemetri.
- Semua data (host, password, SSH key, snippet, koneksi database) disimpan di perangkat Anda dalam vault
  terenkripsi (Argon2id + XChaCha20-Poly1305). Master password tidak pernah disimpan atau dikirim.
- Bila Anda mengaktifkan sync, salinan vault **terenkripsi** disimpan di folder tersembunyi aplikasi
  (`appDataFolder`) di Google Drive milik Anda sendiri. GoShell hanya meminta izin `drive.appdata`,
  `openid`, `email`, dan `profile`.
- Audit log disimpan terenkripsi hanya di perangkat Anda (`%LOCALAPPDATA%\GoShell\audit`) dan tidak disinkron.
- Koneksi keluar yang dibuat GoShell sendiri: server yang Anda hubungkan, Google (bila sync aktif), dan
  GitHub API untuk memeriksa pembaruan.

Rincian teknis: `docs/RANCANGAN.md` §3–§4.
