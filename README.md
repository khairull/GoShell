# GoShell

**Klien SSH native untuk Windows dengan fokus keamanan** — terminal SSH, SFTP, klien database,
SSH key, port forwarding, dan proxy dalam satu aplikasi. Data terenkripsi di perangkat, sync opsional
lewat Google Drive milik sendiri, dan audit log terenkripsi untuk kebutuhan investigasi.

> Diturunkan dari [Djie Shell](https://github.com/masadjie/djie-shell) (MIT) — lihat [NOTICE.md](NOTICE.md).
> Status: **v0.1.0 dalam pengembangan** — lihat [docs/STATUS.md](docs/STATUS.md).

## Fitur

| Area | Isi |
|---|---|
| Hosts & terminal | Grup, tag, warna; password / SSH key / agent; jump host; proxy SOCKS5/HTTP; terminal lokal PowerShell/CMD/WSL; info server dengan grafik live |
| SFTP | Dua panel, upload/download folder dengan progress & batal, chmod |
| Database | MySQL/MariaDB, PostgreSQL, SQL Server, SQLite, Redis, MongoDB, ClickHouse — langsung, TLS, atau lewat tunnel SSH |
| Keychain & tunnel | Ed25519 / impor OpenSSH; port forwarding L/R/D |
| Keamanan | Vault Argon2id + XChaCha20-Poly1305, Windows Hello, verifikasi fingerprint host, TLS DB terverifikasi, audit log berantai |

### Yang baru dibanding Djie Shell
- **Verifikasi fingerprint** untuk server baru (tidak ada lagi penerimaan diam-diam), sertifikat host di-pin.
- **Ganti master password** + sync otomatis menyesuaikan di perangkat lain.
- **TLS database terverifikasi** secara default, dengan CA kustom per koneksi.
- **Audit log** terenkripsi & tahan-ubah (rantai hash) dengan ekspor CSV.
- Perlindungan dari path traversal SFTP, argument/command injection lewat data host, kebocoran password
  ke jump host / prompt OTP, dan rahasia di riwayat perintah.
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

Prasyarat: Rust (`rustup`), .NET 9 SDK, VS Build Tools 2022 (C++ & Clang), Inno Setup 6.

```powershell
cd core; cargo test --lib
```

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-core-windows.ps1
```

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-windows-installer.ps1 -Version 0.1.0
```

Sync Google Drive butuh OAuth Client ID milik Anda sendiri — lihat [docs/RANCANGAN.md §9](docs/RANCANGAN.md).

## Lisensi

MIT — [LICENSE](LICENSE).
