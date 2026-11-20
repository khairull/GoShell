# Status Implementasi — GoShell v0.1.0

Diperbarui: 2026-11-21. Legenda: ✅ selesai & teruji · 🟡 kode ada, **belum dikompilasi/diuji** · ⬜ belum dikerjakan

> Lingkungan pengembangan saat ini belum memiliki .NET 9 SDK, sehingga perubahan di `apps/windows`
> belum pernah dikompilasi. Core Rust sudah dikompilasi dan diuji (`cargo test`: 23 tes unit lulus;
> tes integrasi DB/SFTP butuh Docker via `scripts/test-*.sh` dan belum dijalankan).

## Rebrand & fondasi

| Item | Status | Catatan |
|---|---|---|
| Nama, AppId installer, folder data, nama exe/DLL | ✅ | AppId baru `{B2F0C7A4-3E59-4C1D-8A6B-5D9E2F41C7E3}` |
| Format vault `GOSH` v2 (parameter KDF di header) | ✅ | `core/src/crypto.rs` |
| Hapus macOS, website, promo, donasi, data kontak pembuat asli | ✅ | |
| Logo/ikon sementara | ✅ | `Assets/logo.png`, `goshell.ico` (bisa diganti) |
| OAuth Client ID diisi saat build | 🟡 | `-p:GoogleClientID=` / secret CI `GOSHELL_GOOGLE_CLIENT_ID` |

## Perbaikan keamanan (RANCANGAN §7)

| # | Item | Core | App Windows |
|---|---|---|---|
| 1 | Sertifikat host di-pin seperti kunci biasa | ✅ | — |
| 2 | Path traversal SFTP | ✅ `safe_file_name` + cek prefix | — |
| 3 | TLS DB terverifikasi default, CA kustom, tanpa fallback plaintext | ✅ (kompilasi; uji integrasi belum) | ⬜ toggle di editor koneksi |
| 4 | Argument injection hostname | ✅ `validate_host`, dipanggil saat simpan | 🟡 validasi + `--` di `SshCommand` |
| 5 | Injeksi `ProxyCommand` | ✅ validasi host proxy | 🟡 parameter via environment |
| 6 | Error known_hosts ≠ diterima | ✅ | — |
| 7 | Password ke jump host / OTP | ✅ keyboard-interactive | 🟡 askpass terarah (`Askpass` di `Program.cs`) |
| 8 | OAuth macOS `state` | N/A | — |
| 9 | Checksum rilis & updater | — | 🟡 `SHA256SUMS.txt` di CI, verifikasi di updater; Actions di-pin SHA ✅ |
| 10 | Rahasia di riwayat perintah | — | 🟡 filter C# & JS (regex teruji di .NET dan Node) |

## Fitur baru (RANCANGAN §8)

| Fitur | Core | App Windows |
|---|---|---|
| Verifikasi fingerprint host | ✅ `UnknownHostKey`, `known_hosts_trust`, `key_fingerprint` | 🟡 dialog (MessageBox) untuk SFTP/DB/info server & askpass OpenSSH |
| Ganti master password | ✅ `change_password`, `adopt_remote` | ⬜ halaman pengaturan + alur `KeyMismatch` saat sync + perbarui kunci Windows Hello |
| Opsi TLS per koneksi DB | ✅ `tls_verify`, `tls_ca_pem` | ⬜ toggle + kolom CA + peringatan |
| Audit log & ekspor CSV | ✅ `enable_audit`, `audit`, `audit_entries`, `audit_export_csv` | 🟡 aktif saat unlock + event sesi/sync/update; ⬜ halaman Audit |
| Pengaturan riwayat perintah | — | 🟡 kunci `terminal.history`; ⬜ toggle di UI |

## Langkah berikutnya

1. Pasang .NET 9 SDK + VS Build Tools (C++ & Clang) + Inno Setup → jalankan `scripts\build-core-windows.ps1`
   lalu build app; perbaiki error kompilasi (terutama nama properti binding UniFFI untuk varian error baru:
   `host`, `port`, `algorithm`, `fingerprint`, `pubkey`, `prompt`, `name`, `reason`).
2. UI: halaman Audit, ganti master password (+ `adopt_remote` saat `KeyMismatch`), opsi TLS di editor DB,
   toggle riwayat perintah.
3. Jalankan `scripts/test-sftp.sh` dan `scripts/test-db.sh` (Docker) untuk uji integrasi TLS & host key.
4. Uji manual: terminal dengan/ tanpa password tersimpan, jump host, proxy, port forwarding (dialog askpass).
