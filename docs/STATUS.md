# Status Implementasi — GoShell v0.1.0

Diperbarui: 2026-11-21. Legenda: ✅ selesai & teruji · 🟡 terkompilasi, **belum diuji end-to-end** · ⬜ belum dikerjakan

> Build: core Rust lulus `cargo test` (23 tes unit; tes integrasi DB/SFTP via Docker belum dijalankan).
> App Windows **terkompilasi** (x64, .NET 9.0.321, 0 error) dan installer x64 berhasil dibuat.
> Uji manual 2026-11-21: app terbuka, vault dibuat lewat onboarding, audit log terbentuk;
> askpass diuji 6 kasus (host tujuan & key sesi dijawab; jump host, OTP, key lain ditolak).
> Uji UI 2026-11-21: halaman Audit (filter, status integritas, deteksi baris dihapus), ganti master password
> (password salah ditolak, sukses tercatat di audit), opsi TLS di editor DB (peringatan saat validasi dimatikan).
> Legenda 🟡 di bawah kini berarti **terkompilasi, belum diuji end-to-end** dengan server SSH sungguhan.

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
| 3 | TLS DB terverifikasi default, CA kustom, tanpa fallback plaintext | ✅ (kompilasi; uji integrasi belum) | ✅ toggle validasi, CA PEM (ketik/file), peringatan |
| 4 | Argument injection hostname | ✅ `validate_host`, dipanggil saat simpan | 🟡 validasi + `--` di `SshCommand` |
| 5 | Injeksi `ProxyCommand` | ✅ validasi host proxy | 🟡 parameter via environment |
| 6 | Error known_hosts ≠ diterima | ✅ | — |
| 7 | Password ke jump host / OTP | ✅ keyboard-interactive | ✅ askpass terarah (diuji 6 kasus) |
| 8 | OAuth macOS `state` | N/A | — |
| 9 | Checksum rilis & updater | — | 🟡 `SHA256SUMS.txt` di CI, verifikasi di updater; Actions di-pin SHA ✅ |
| 10 | Rahasia di riwayat perintah | — | 🟡 filter C# & JS (regex teruji di .NET dan Node) |

## Fitur baru (RANCANGAN §8)

| Fitur | Core | App Windows |
|---|---|---|
| Verifikasi fingerprint host | ✅ `UnknownHostKey`, `known_hosts_trust`, `key_fingerprint` | 🟡 dialog (MessageBox) untuk SFTP/DB/info server & askpass OpenSSH |
| Ganti master password | ✅ `change_password`, `adopt_remote` | ✅ dialog di Akun → Keamanan (diuji lokal); 🟡 alur `KeyMismatch`/`adopt_remote` saat sync & pembaruan kunci Windows Hello belum diuji dengan Google Drive |
| Opsi TLS per koneksi DB | ✅ `tls_verify`, `tls_ca_pem` | ✅ editor koneksi (diuji tampilan) |
| Audit log & ekspor CSV | ✅ `enable_audit`, `audit`, `audit_entries`, `audit_export_csv` | ✅ aktif saat unlock, halaman Audit (diuji); 🟡 tombol Ekspor CSV di UI belum diklik (fungsi core teruji), event sesi/sync/update belum diuji end-to-end |
| Pengaturan riwayat perintah | — | ✅ toggle + hapus riwayat di Akun → Keamanan |

## Langkah berikutnya

1. Uji end-to-end dengan server SSH (Docker): dialog fingerprint untuk terminal, SFTP, tunnel DB; jump host; proxy;
   port forwarding. Jalankan `scripts/test-sftp.sh` dan `scripts/test-db.sh`.
2. Build ARM64 (`-Arch ARM64`) dan uji di perangkat ARM bila tersedia.
3. Siapkan OAuth Client ID Google milik GoShell bila sync dibutuhkan, lalu uji ganti password di dua perangkat
   (alur "Perlu master password baru").
