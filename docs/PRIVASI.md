# Kebijakan Privasi GoShell

- GoShell tidak memiliki server dan tidak mengirim telemetri.
- Semua data (host, password, SSH key, snippet, koneksi database, koleksi API Client, riwayat & kueri favorit database)
  disimpan di perangkat Anda dalam vault terenkripsi (Argon2id + XChaCha20-Poly1305). Master password tidak pernah
  disimpan atau dikirim.
- Bila Anda mengaktifkan sync, salinan vault **terenkripsi** disimpan di penyimpanan milik Anda sendiri:
  - **Nextcloud** (mis. https://gocloud.gorontaloprov.go.id): file `GoShell/vault.goshell`. GoShell hanya memegang
    *app password* yang bisa Anda cabut kapan saja dari Nextcloud → Settings → Security.
  - **Google Drive**: folder tersembunyi aplikasi (`appDataFolder`); izin yang diminta hanya `drive.appdata`,
    `openid`, `email`, dan `profile`.
  Admin server/penyedia hanya melihat data terenkripsi.
- **Team** membagikan aset yang Anda pilih (host, snippet, dll.) kepada anggota yang diundang lewat Nextcloud, dengan
  enkripsi end-to-end. Pengelola Team bisa memilih agar password tidak ikut dibagikan.
- Audit log disimpan terenkripsi hanya di perangkat Anda (`%LOCALAPPDATA%\GoShell\audit`) dan tidak disinkron.
  Masa simpannya bisa diatur (bawaan 12 bulan) di Akun → Penyimpanan log.
- Rekaman sesi terminal (bila diaktifkan) disimpan **terenkripsi** (`.gslog`) hanya di perangkat Anda dan dihapus
  otomatis sesuai pengaturan (bawaan: lebih tua dari 30 hari, atau bila total melebihi 500 MB). Ekspor ke teks biasa
  hanya terjadi atas permintaan Anda.
- **SFTP antar server**: berkas dipindahkan lewat PC ini — diunduh ke folder sementara
  (`%LOCALAPPDATA%\GoShell\sftp-relay`) lalu diunggah ke server tujuan; folder itu langsung dihapus. Kredensial satu
  server tidak pernah dikirim ke server lain.
- Koneksi keluar yang dibuat GoShell sendiri: server yang Anda hubungkan (SSH, SFTP, database, API Client — termasuk
  login OAuth2 di browser bila Anda memakainya, JumpServer, port forwarding), Nextcloud/Google (bila sync atau Team
  aktif), dan Microsoft Store (khusus versi Store, lihat di bawah).
- **Pembaruan aplikasi**
  - Versi Microsoft Store (mulai 0.9.0): memeriksa dan memasang pembaruan dari dalam aplikasi lewat Microsoft Store
    (`StoreContext`). Pemeriksaan ini hanya berkomunikasi dengan Microsoft Store dan tunduk pada
    [Pernyataan Privasi Microsoft](https://privacy.microsoft.com/); GoShell tidak mengirim data vault apa pun.
  - Versi installer: tidak memeriksa pembaruan sendiri (updater di dalam app sudah dihapus); unduh installer terbaru
    secara manual.

## Agen AI (opsional)

Menu **Agen AI** membuka tab Claude Code, Codex, atau Antigravity yang bisa menjalankan perintah di server Anda.

- **Program pihak ketiga.** CLI agen (`claude`, `codex`, `agy`) tidak dibawa GoShell: Anda sendiri yang memasang dan
  login di CLI tersebut. Percakapan Anda dengan agen dikirim CLI itu ke penyedia AI pilihan Anda (Anthropic, OpenAI,
  atau Google) dan tunduk pada kebijakan privasi penyedia tersebut. GoShell tidak mengirim data ke server GoShell (tidak
  ada server GoShell). `goshell-bridge.exe` hanya menghubungkan CLI agen dengan GoShell lewat named pipe lokal
  (khusus akun Windows Anda, token acak per tab) dan tidak membuat koneksi jaringan.
- **Data yang dilihat agen.** Agen hanya menerima: label server (tanpa alamat, username, atau kredensial) beserta grup,
  tag, dan OS; serta perintah dan output/layar dari tab server yang dibuka untuk agen. Output disaring dulu
  (`Agent/SecretRedact.cs`): kunci privat, token berformat dikenal (GitHub, GitLab, Slack, Google, AWS, OpenAI/Anthropic,
  JWT, dll.), pasangan `password=…`/`token: …`/`secret`, opsi `--password`, `mysql -p…`, `define()` PHP,
  `IDENTIFIED BY`, dan hash kata sandi (`/etc/shadow`, `.htpasswd`) diganti `***`; output dipotong maks. 400 baris /
  32 KB. Penyaringan bersifat upaya terbaik — rahasia berformat tak dikenal bisa lolos, karena itu perintah yang membaca
  berkas atau pola rahasia ditandai **sensitif** di dialog persetujuan. Password, SSH key, dan kredensial server tetap
  di vault dan tidak pernah diberikan ke agen; prompt sudo diisi GoShell.
- **Persetujuan.** Setiap perintah agen menunggu persetujuan Anda (bisa diedit atau ditolak; kedaluwarsa 5 menit).
  Perintah berisi karakter tersembunyi, program interaktif, dan server non-POSIX ditolak sebelum dialog. Host milik
  Team bisa dipakai agen dengan persetujuan yang sama.
- **Audit.** Aktivitas agen (perintah dijalankan/ditolak, exit code, durasi, sidik SHA-256 output — bukan output
  utuh, ambil alih, hentikan) dicatat di Audit lokal terenkripsi (filter "Agen AI"), setelah disaring dengan cara yang
  sama.
- **Berkas yang disentuh di luar GoShell.** Folder kerja agen `%LOCALAPPDATA%\GoShell\agent\<agen>` berisi berkas
  petunjuk (`CLAUDE.md`/`AGENTS.md`/`GEMINI.md`) dan konfigurasi MCP sementara (dihapus saat agen dihentikan).
  Konfigurasi `~/.claude` dan `~/.codex/config.toml` tidak diubah (server MCP diberikan per sesi). Khusus Antigravity:
  GoShell menambahkan entri `goshell` ke `~/.gemini/config/mcp_config.json` saat tab dibuka dan mencabutnya saat tab
  ditutup/agen dihentikan (entri sisa crash dicabut saat GoShell dibuka lagi); entri lain di berkas itu tidak diubah.
- **Lokal per perangkat.** Pengaturan agen hanya ada di PC ini — tidak masuk vault, tidak ikut sync, dan tidak pernah
  dibagikan ke Team.
- **Mematikan fitur.** Tambahkan `"agentAi.enabled": false` di `%LOCALAPPDATA%\GoShell\settings.json` (atau variabel
  lingkungan `GOSHELL_AGENT_AI=0`); menu Agen AI hilang dan tidak ada CLI agen yang dijalankan. Selama tidak ada tab
  agen yang dibuka, fitur ini tidak mengirim apa pun.

Rincian teknis: `docs/RANCANGAN.md` §3–§4, `docs/RENCANA-AGEN-AI.md` §0, §0.3, §0.4.
