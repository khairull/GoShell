# GoShell

**Klien SSH native untuk Windows dengan fokus keamanan** — terminal SSH, SFTP, klien database,
SSH key, port forwarding, dan proxy dalam satu aplikasi. Data terenkripsi di perangkat, sync opsional
lewat GoCloud/Nextcloud dan/atau Google Drive milik sendiri, dan audit log terenkripsi untuk kebutuhan investigasi.

> Lisensi MIT — lihat [LICENSE](LICENSE) dan [NOTICE.md](NOTICE.md).
> Status: **v0.8.2** — lihat [docs/STATUS.md](docs/STATUS.md).
> Microsoft Store: **[GoShell SSH Client](https://apps.microsoft.com/detail/9NLMVVDMN0VZ)**.

## Fitur

| Area | Isi |
|---|---|
| Hosts & terminal | Grup, tag, warna; password / SSH key / agent; jump host; proxy SOCKS5/HTTP; terminal lokal PowerShell/CMD/WSL; info server dengan grafik live & cek pembaruan paket (apt, dnf/yum, zypper, pacman, apk, …) |
| Tampilan terminal | Sorot Otomatis (pewarnaan log ala ccze), font terpasang + JetBrains Mono & Nerd Font bawaan, tema termasuk Neon, Kontras Tinggi, Hacker |
| SFTP | Dua panel, upload/download folder dengan progress & batal, chmod; transfer antar server (panel kiri bisa PC ini atau server lain) |
| Database | MySQL/MariaDB, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse — langsung, TLS, atau lewat tunnel SSH; diagram ERD tersimpan (posisi, warna, grup, keterangan); ekspor Kamus Data Word/Markdown, DBML, DDL; snapshot & Schema Diff dengan SQL migrasi |
| API client | Koleksi, environment, riwayat, impor Postman/OpenAPI/cURL |
| Keychain & tunnel | Ed25519 / impor OpenSSH; port forwarding L/R/D |
| Team | Berbagi host/key/snippet/DB terenkripsi end-to-end lewat Nextcloud; peran Ketua/Admin/Anggota; rotasi kunci & pembersihan otomatis saat akses dicabut |
| Keamanan | Vault Argon2id + XChaCha20-Poly1305, Windows Hello, verifikasi fingerprint host, TLS DB terverifikasi, audit log berantai |

### Sorotan keamanan
- **Verifikasi fingerprint** untuk server baru (tidak ada lagi penerimaan diam-diam), sertifikat host di-pin.
- **Ganti master password** + sync otomatis menyesuaikan di perangkat lain.
- **TLS database terverifikasi** secara default, dengan CA kustom per koneksi.
- **Audit log** terenkripsi & tahan-ubah (rantai hash) dengan ekspor CSV.
- Perlindungan dari path traversal SFTP, argument/command injection lewat data host, kebocoran password
  ke jump host / prompt OTP, dan rahasia di riwayat perintah.
- **Melihat kata sandi tersimpan** wajib master password atau Windows Hello, terlihat sesuai durasi yang diatur lalu disembunyikan otomatis.
- **Auto-isi password sudo** hanya di prompt asli server yang dikenal; selain itu minta konfirmasi.
- Pembaruan (bila build diberi repo resmi + kunci rilis) hanya diterima jika `SHA256SUMS.txt` bertanda tangan Ed25519 yang valid.

Rincian: [docs/RANCANGAN.md](docs/RANCANGAN.md).

## Struktur

```
core/              goshell-core (Rust): vault, SSH/SFTP, proxy, database, audit — diekspor via UniFFI
apps/windows/      App Windows (WinUI 3 + WebView2/xterm.js + ConPTY), installer Inno Setup
scripts/           Build core, installer Windows, tes integrasi (Docker)
docs/              Rancangan, status, privasi
```

## Development (Windows)

Prasyarat: Rust (`rustup`), .NET 10 SDK, VS Build Tools 2022 (C++ & Clang), Inno Setup 6.7+, Node.js (tes JavaScript). Build cargo memakai `AWS_LC_SYS_PREBUILT_NASM=1`.

```powershell
cd core; cargo test --lib
```

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-core-windows.ps1
```

```powershell
dotnet run --project apps/windows/GoShell.Tests
```

```powershell
node apps/windows/GoShell.Tests/highlight.test.js
```

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows-installer.ps1 -Version 0.8.2 -Arch x64
```

### Microsoft Store

Paket untuk Partner Center (GoShell SSH Client, x64 + ARM64, tidak ditandatangani — Microsoft yang menandatangani):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows-store.ps1 -Version 0.8.2
```

Hasil `dist\GoShell-<versi>-Store.msixbundle`; versi paket `x.y.z.0` harus selalu naik. Listing, catatan rilis, alasan
`runFullTrust`, langkah rilis, dan catatan sertifikasi: [docs/STORE-LISTING.md](docs/STORE-LISTING.md). Updater di dalam
aplikasi sudah dihapus (versi Store diperbarui oleh Store, versi installer diunduh manual); pembaruan in-app via `StoreContext` direncanakan untuk rilis Store berikutnya.

Sync Google Drive butuh OAuth Client ID milik Anda sendiri — lihat [docs/RANCANGAN.md §9](docs/RANCANGAN.md).

## Lisensi

MIT — [LICENSE](LICENSE).
