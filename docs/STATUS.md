# Status Implementasi — GoShell v0.9.3 (core 1.3.0)

Diperbarui: 2026-12-14. Legenda: ✅ selesai & teruji · 🟡 terkompilasi, **belum diuji end-to-end** · ⬜ belum dikerjakan

Microsoft Store: **GoShell SSH Client** (`9NLMVVDMN0VZ`) — v0.7.7 terbit; v0.8.2 dikirim ke sertifikasi 2026-12-01 (paket Store 0.8.2.0 sudah terpasang dari Store di PC pengembang 2026-12-10, jadi kemungkinan sudah terbit — cek Partner Center); **0.9.0 terbit** (submission 3, dikirim 2026-12-11; tag `v0.9.0` = `f2c621b`).

> **Evaluasi tiga platform (2026-12-10):** saran prioritas & rancangan lintas Windows/Android/Linux (kompatibilitas vault & schema 4, penyatuan core, CI GitLab, rilis bertanda tangan, paritas fitur) ada di [SARAN-PRIORITAS-RANCANGAN.md](SARAN-PRIORITAS-RANCANGAN.md); hasil uji kompatibilitas vault di [UJI-KOMPAT-VAULT.md](UJI-KOMPAT-VAULT.md).

### v0.9.2 — Perbaikan (Windows, 2026-12-14)
| Item | Status | Catatan |
|---|---|---|
| **Rilis Windows 0.9.3 (core 1.3.0)** | ✅ dibuild 2026-12-15 | Tag `v0.9.3`. Perbaikan galeri skrinsut: "Buat laporan…" dan filter menu membuat daftar kosong (ComboBox filter dipakai ulang ke induk baru → "No installed components were detected"). `dist/GoShell-0.9.3-Windows-x64-Setup.exe` (58,1 MB, SHA-256 `53E76FE90A120BB1B7C0587771C37C2EC187703C10ABCA92F4712F7A95E128E9`); `dist/GoShell-0.9.3-Store.msixbundle` (168,7 MB, SHA-256 `D4EEE6F0451AFCCD08A81F8F444F2498242AA6D0AFE2A61326D9191D5090F6A7`) |
| **Rilis Windows 0.9.2 (core 1.3.0)** | ✅ dibuild 2026-12-15 | Tag `v0.9.2` (`862cbf5`). `dist/GoShell-0.9.2-Windows-x64-Setup.exe` (58,1 MB, SHA-256 `D601210AFB117B9932188241335E0091FB64E901625EE0BE93546885D2D657CE`); `dist/GoShell-0.9.2-Store.msixbundle` (168,7 MB, SHA-256 `D30709371E20F312F29FDBC8B06C8D30C4A1742BA8DA288ABDDD623FC0E8FC7D`). What's new di STORE-LISTING.md |
| **Isi password sudo otomatis di Ubuntu 25.10+/26.04 (sudo-rs)** | ✅ C# 110/110 | sudo-rs memakai prompt `[sudo: authenticate] Password:` (tanpa nama user) dan pesan gagal "Authentication failed" — dulu tidak dikenali `Terminal/SudoGuard.cs`. Kini diisi otomatis dari prompt `user@host` asli; nama user lain tetap ditolak; berhenti setelah password ditolak. Belum diuji ke server Ubuntu 26 sungguhan |
| **Tab agen tidak berkedip; menu agen tanpa klik kanan** | ✅ uji demo | Mulai/selesai perintah agen tidak lagi menggambar ulang baris tab (event ringan `agent`): ikon/tooltip diperbarui di tempat, menu klik kanan yang terbuka tidak tertutup. Ikon agen di tab bisa diklik (Kembalikan ke agen / Batalkan perintah / Hentikan agen); bilah mengambang kanan atas saat tab diambil alih (tidak mengubah ukuran terminal agar gema pembungkus tidak digambar ulang ConPTY); halaman Agen AI punya tombol per server |

### v0.9.2 — Skrinsut tahap 1–3 (Windows, 2026-12-14)
| Item | Status | Catatan |
|---|---|---|
| **Tombol kamera + skrinsut terenkripsi** ([RENCANA-SKRINSUT.md](RENCANA-SKRINSUT.md) §11.1) | ✅ C# 100/100, uji demo | Ikon kamera di title bar (semua menu): klik = terminal aktif / tampilan ini, menu panah = tampilan, seluruh jendela, terminal, salin ke clipboard, galeri. `Ctrl+Shift+S` (+Alt = jendela), juga dari dalam terminal dan menu klik kanan terminal. Tanpa Windows.Graphics.Capture → tidak ada kapabilitas baru di build Store. Berkas `.gsshot` (AES-256-GCM, kunci turunan `recording_key`) di `LocalDir\screenshots\yyyy-MM`; skrinsut terminal menyimpan teks layar tersaring `SecretRedact`. Galeri: lihat, catatan, salin gambar/teks, ekspor PNG (peringatan), hapus. Tidak menyentuh core/format vault |
| **Laporan dari skrinsut + alat MCP** ([RENCANA-SKRINSUT.md](RENCANA-SKRINSUT.md) §11.2) | ✅ C# 103/103, uji demo · 🟡 agen sungguhan | Galeri mode pilih / menu kamera → formulir (jenis Pekerjaan/Insiden/Perubahan/Bebas, judul, catatan, pembuat). "Laporan sederhana" membuat `Dokumen\GoShell\Laporan\<tanggal>-<judul>\` (`gambar\`, `bahan.md`, `laporan.md`, `laporan.html`) tanpa AI. Pilihan Claude Code/Codex/Antigravity membuka tab agen dengan prompt awal + `--add-dir` folder laporan (belum diuji dengan agen sungguhan). Alat MCP `daftar_skrinsut` (metadata) dan `ambil_skrinsut` (PNG + teks, dengan persetujuan, dihapus saat tab agen ditutup) |
| **Samarkan / potong + `skrinsut_terminal`** ([RENCANA-SKRINSUT.md](RENCANA-SKRINSUT.md) §11.3) | ✅ C# 106/106, uji demo | Penampil galeri → "Samarkan / potong…": seret kotak (warna padat / area potong), hasil salinan baru terenkripsi, teks terminal tidak ikut kecuali dicentang. Agen bisa memotret tab server miliknya lewat `skrinsut_terminal` setelah disetujui (tersimpan di galeri, ditandai nama agen). Tombol kamera kini tetap bisa diklik saat tab terminal terbuka |

### Belum dirilis — schema vault 4 fase B (2026-12-11)
| Item | Status | Catatan |
|---|---|---|
| **Titik tulis schema 4** (`core/src/model.rs`, `vault.rs`, `team.rs`) | ✅ core 74/74, compat_vault 11/11, Team e2e 1/1, sync e2e 1/1, known_hosts 1/1 | Syarat fase B (SARAN §3.1) terpenuhi: fase A ada di Windows 0.9.0 (Store), Linux 0.8.4 dan Android (`1e8beb4`), dan semua perangkat pengguna sudah memakainya. Konstanta baru `SCHEMA_DB_META` dan `SCHEMA_TEAM_SYNC` (= 4): `set_db_meta`, Admin mengeluarkan anggota (`pending_removals`), share team hilang (`missing_share_syncs`), dan koleksi API bersama (`team_set_api_shared`, paket Ketua yang mengubah koleksi → `api_shared_at`) kini menulis `schema` 4. Operasi lain tetap menulis ≤ 3 (`SCHEMA_KNOWN_HOSTS`/`SCHEMA_TEAM`), jadi core yang hanya kenal schema 3 baru menolak vault (`VaultTooNew`) bila fitur baru dipakai — bukan diam-diam membuang datanya. `remove_requests` hanya ada di paket Team, tidak di vault. Tes `fase_a_*` diganti `fase_b_*` (vault.rs, team.rs) dan `fase_b_hanya_set_db_meta_menulis_schema_4` (compat_vault.rs) |
| Uji lintas core (`scripts\uji-kompat-vault.ps1`) | ✅ 0 masalah | 2026-12-11: Windows 1.3.0 (`bb4a914` + naik versi), Android HEAD/working tree `6e83a2d` (fase B), Linux 0.8.6 `8efe5ce` (fase B) |
| **Rilis Windows 0.9.1 (core 1.3.0)** | ✅ dibuild | Versi `GoShell.csproj` 0.9.1, core 1.3.0, `Package.appxmanifest` 0.9.1.0. `dist/GoShell-0.9.1-Windows-x64-Setup.exe` (58,0 MB, SHA-256 `C9B8E673889BD6205F924552C0E3F523602844D500965E47E46A14A2EA62715B`, versi `0.9.1+bb4a914`); `dist/GoShell-0.9.1-Store.msixbundle` (168,6 MB, SHA-256 `DCEE4FA1823B924B5C0F98E8E0BD4B1CD2C44271C96309C285DEE801E1D16B69`). What's new di STORE-LISTING.md. Galaxy A10s pengguna harus diperbarui ke Android dengan fase A/B sebelum fitur schema 4 dipakai |
| Android & Linux | ⬜ | Pasang titik tulis yang sama (konstanta + `set_db_meta` + `mark_team_sync` di `team_set_api_shared`, `apply_master_bundle`, `team_remove_member` Admin, `sync_as_member`) dan salin tes `fase_b_*` |

### v0.9.0 (core 1.2.0) — Persiapan rilis Microsoft Store (2026-12-10)
| Item | Status | Catatan |
|---|---|---|
| **Versi** | ✅ | Aplikasi Windows **0.9.0** (`GoShell.csproj`), core **1.2.0** (`core/Cargo.toml` + `Cargo.lock`) — versi core gabungan yang akan diikuti Android & Linux; versi aplikasi tetap terpisah dari versi core (SARAN §3.2). Versi core hanya dipakai untuk tampilan (`core_version`) dan User-Agent sync. `Package.appxmanifest` → `0.9.0.0` (ditulis `build-windows-store.ps1`) |
| **Pembaruan in-app versi Store** (`Core/StoreUpdate.cs`, `Core/StoreUpdateLogic.cs`) | ✅ build Debug & Store, 7 tes baru (C# 96/96), uji demo | `StoreContext` (+ `InitializeWithWindow`): cek 8 detik setelah shell tampil lalu tiap 6 jam (1 jam setelah gagal), tombol *Periksa pembaruan* di Tentang/dialog Tentang. Banner "GoShell x.y.z tersedia — Perbarui sekarang / Nanti" (wajib = merah, hanya bisa disembunyikan 30 menit), konfirmasi bila ada sesi SSH/SFTP/tunnel/agen/DB aktif, progres unduh/pasang, `RegisterApplicationRestart`. Opsi Akun *Pasang pembaruan saat GoShell ditutup* (`TrySilentDownloadAndInstall…`, batas 2 menit). Aktif hanya pada build Store (`STORE_BUILD`) yang berjalan sebagai paket; demo Debug `GOSHELL_DEMO_STOREUPDATE=1|mandatory` (+ `_AUTO=1`, `_SLOW=1`). Galat dicatat `error.log` (`store-update`). **Belum diuji:** pemanggilan Store sungguhan, restart setelah pasang, pasang saat ditutup — butuh versi lebih baru yang sudah terbit di Store |
| **Schema vault 4 fase A** (`core/src/model.rs`, `vault.rs`, `team.rs`) | ✅ core 68/68, compat_vault 11/11, Team e2e 1/1 | `VAULT_SCHEMA = 4` (vault schema 4 dibuka & di-merge, nilai 4 dipertahankan), tetapi titik tulis memakai `SCHEMA_KNOWN_HOSTS` / `SCHEMA_TEAM` (= 3), jadi Windows **tidak pernah menulis 4** dan Android 1.1.1 / Linux 0.8.3 tidak terkunci. Tes `fase_a_*` membaca schema mentah dari berkas setelah >20 jenis operasi tulis. Schema 5 tetap ditolak tanpa mengubah vault lokal. Uji lintas core: [UJI-KOMPAT-VAULT.md](UJI-KOMPAT-VAULT.md) "Hasil ulang 2026-12-10". Android & Linux perlu menerapkan langkah yang sama (lihat di bawah) |
| Pekerjaan untuk Android & Linux | ⬜ | Naik ke core 1.2.0; port W3 (`audit_key` langsung disimpan), W4 (pola tulis bertahap), penulisan atomik berkas sementara unik, dan fase A: `VAULT_SCHEMA = 4`, `SCHEMA_KNOWN_HOSTS = SCHEMA_TEAM = 3` di `push_known_host` (Android vault.rs:492, Linux vault.rs:732) dan `ensure_identity` (Android team.rs:1706, Linux team.rs:1713), tes `fase_a_*`. Fase B baru setelah fase A tersebar di ketiga platform |
| Aksesibilitas & perapian | ✅ | Tombol ikon (`Ui.IconBtn`/`ToolIcon`) kini punya nama UI Automation = teks tooltip; peringatan CA2014 (`stackalloc` dalam loop, `Terminal/SessionRecorder.cs`) diperbaiki → build Debug 0 peringatan; versi NuGet dikunci (`WindowsAppSDK 1.7.260224002`, `SDK.BuildTools 10.0.26100.9457`, `System.IO.Ports 10.0.16`); teks Tentang "Windows & macOS" dikoreksi |
| Dokumen Store & privasi | ✅ | `PRIVASI.md` + bahan web `KEBIJAKAN-PRIVASI-WINDOWS.md`: bagian Agen AI (data yang diterima agen, penyaringan, persetujuan, audit, `~/.gemini`), pembaruan in-app Store, koneksi keluar. `STORE-LISTING.md`: What's new 0.9.0 (1.357 karakter), deskripsi & fitur diperbarui, usulan alasan `runFullTrust` 492 karakter (teks lama 534 > batas 500), draf *Notes for certification*. Halaman web https://elkhair.my.id/kebijakan-privasi masih versi 0.7.7 — perbarui sebelum submit |
| Bundle Store 0.9.0 | ✅ dibuild | 2026-12-10: `dist/GoShell-0.9.0-Store.msixbundle` (168,6 MB, SHA-256 `df7d00cc2f73b509b64244964b0225a294a41d538518292301337f5f287e0e35`): `GoShell_0.9.0.0_x64.msix` + `_arm64.msix`, Identity `eLKhairDev.GoShellSSHClient` 0.9.0.0, `goshell-bridge.exe` & `goshell_core.dll` 1.2.0 ikut, client OAuth Google tertanam. Peringatan packaging: `mspdbcmf.exe` tidak ada → paket simbol tidak dibuat (tidak wajib untuk Store). Belum diunggah ke Partner Center |
| Uji paket MSIX (Agen AI, data) | ⬜ | Belum: Mode Pengembang tidak aktif dan paket Store 0.8.2 dengan identitas yang sama terpasang di PC ini. Uji di PC/VM lain atau lewat *package flight* Partner Center sebelum publik |
| Tes gabungan | ✅ | core `cargo test --lib` 68/68, `compat_vault` 11/11, `team_nextcloud` 1/1, `known_hosts_vault` 1/1; C# 96/96; Node 12/12; build Debug x64 0 peringatan |

### v0.9.0 — Header halaman tidak ikut menggulir (Windows, masukan pengguna)
| Item | Status | Catatan |
|---|---|---|
| **Judul + toolbar tetap di atas, hanya daftar yang menggulir** (`Core/Ui.cs` `Ui.Page`) | ✅ 89/89 tes C#; diuji di app Debug | 2026-12-10. Sebelumnya header ada di dalam `ScrollViewer`, jadi judul, ringkasan ("33 server · 33 online"), tombol ikon, kotak cari dan "+ Baru" ikut hilang saat daftar panjang digulir. Kini `Ui.Page(header, isi)` = Grid `Auto,*`: header di baris atas, `ScrollViewer` hanya membungkus isi; jarak awal sama dengan tata letak lama. Dipakai di Hosts, Keychain, Port Forwarding, SFTP (pemilih server), Database (daftar koneksi), Snippets, Agen AI, Known Hosts, Logs, Audit (filter ikut tetap), Team (belum terhubung / belum ada team). Team berisi, Kamus CLI dan API Client sudah begitu sebelumnya; Akun dan Tentang tidak punya toolbar, jadi dibiarkan. Hosts: header dirender ulang di `Border` tetap, jadi posisi gulir terjaga saat ganti layout/urutan/filter/cari. Uji (vault demo + 30 host dari CSV, UI Automation): judul tetap di posisi yang sama dari 0% sampai 100% gulir di Hosts, Agen AI, Known Hosts, Audit; halaman lain isinya muat tanpa gulir |

### v0.9.0 — Standar penulisan berkas di core (mengikuti core Linux)
| Item | Status | Catatan |
|---|---|---|
| **Berkas sementara unik saat menyimpan vault** (`core/src/vault.rs` `persist_with`) | ✅ core 63/63, kompat tidak berubah (6 masalah lama, rincian identik) | 2026-12-10. Sebelumnya selalu menulis ke `vault.tmp` (nama tetap) → dua penulisan bisa saling timpa dan sisa berkas lama ikut ter-rename. Kini `<vault>.<uuid>.tmp` dibuat `create_new` (0600 di Unix, folder 0700), `sync_all`, lalu rename; berkas sementara dihapus bila tulis/rename gagal. Sama dengan `persist_with` core Linux. Tes `tulis_gagal_memori_tidak_berubah` kini memblokir penulisan dengan mengganti berkas vault tujuan menjadi folder dan memeriksa tidak ada sisa `*.tmp`. Signature UniFFI tidak berubah; DLL core ikut dibangun ulang saat build installer berikutnya. Android diperbaiki di worktree terpisah `goshell-android-tulis-atomik` (branch `perbaikan/tulis-atomik-core`) |
| **Ekspor known_hosts & CSV audit ditulis atomik** (`core/src/audit.rs` `write_private_atomic`, `vault.rs` `export_known_hosts_file`) | ✅ tes `audit::tests::tulis_atomik_privat` | Helper disalin dari core Linux (commit `61cc91c`): `.<nama>.<uuid>.tmp` di folder yang sama, `create_new`, 0600 di Unix, `sync_all`, rename, dihapus bila gagal. Sebelumnya `<berkas>.tmp` bernama tetap (`ekspor.csv` & `ekspor.txt` sama-sama memakai `ekspor.tmp`) |

### v0.8.7 — Kompatibilitas vault lintas platform (core)
| Item | Status | Catatan |
|---|---|---|
| Uji kompatibilitas vault lintas core (`core/tests/compat_vault.rs`, `scripts/uji-kompat-vault.ps1`) | ✅ | 9 tes core Windows; uji lintas core Windows/Android/Linux. Rincian: [UJI-KOMPAT-VAULT.md](UJI-KOMPAT-VAULT.md) |
| **Pola staged saat menulis vault** (`core/src/vault.rs`, W4) | ✅ core 62/62, kompat 9/9, e2e Team 1/1 | Perubahan dikerjakan pada salinan; data di memori (dan kunci aktif pada `adopt_remote`) baru diganti setelah berkas berhasil ditulis. Sebelumnya bila tulis gagal (disk penuh, berkas terkunci antivirus/OneDrive) memori sudah berubah tetapi berkas belum → aplikasi menampilkan dan kemudian menyinkronkan data yang tidak pernah tersimpan; `adopt_remote` bisa memakai kunci baru padahal berkas masih berkunci lama. Aturan merge dipindah ke fungsi `merge_into` (sama dengan Linux). Signature UniFFI tidak berubah. Android belum |
| **`audit_key` dari remote langsung disimpan** (`core/src/vault.rs` `merge_data`, W3) | ✅ core 61/61, kompat 9/9 | Sebelumnya hanya disalin ke memori (`local_changed = false`) → bila aplikasi ditutup sebelum penulisan lain, kunci audit/rekaman baru dibuat dan berbeda antarperangkat. Kini sama dengan core Linux. Signature UniFFI tidak berubah; DLL core ikut dibangun ulang saat build installer berikutnya. Android menyusul (A3 di [SARAN-PRIORITAS-RANCANGAN.md](SARAN-PRIORITAS-RANCANGAN.md)) |
| Installer 0.8.7 | ✅ dibuild | 2026-12-10: `dist/GoShell-0.8.7-Windows-x64-Setup.exe` (SHA-256 `6b11b2e4de2b2b9e91e4b72dc231fc170a1192ebdcd9a3a98b4a8b08eed48284`) dan `-arm64-Setup.exe` (`08445d0f7a3fa6d5c46d68e1fae289f57394b8cd9745365c71df1ea6a1cd6b61`); core 0.8.7 (W3, W4) dibangun ulang, binding C# tidak berubah, `goshell-bridge.exe` ikut paket. Tag `v0.8.7`. Belum dipasang/diuji dari installer |

### v0.8.6 — Menu & tab Agen AI (masukan pengguna)
| Item | Status | Catatan |
|---|---|---|
| **Menu & tab Agen AI** (masukan pengguna 2026-12-09) | ✅ selesai, 89/89 tes C# | Menu sidebar "Agen AI" (`Views/AgentPage.cs`: mulai agen, agen aktif, riwayat perintah 7 hari, cara kerja); menu + jadi satu entri "Agen AI…"; filter "Agen AI" di Audit. Tab agen diringkas (tanpa bingkai/label kelompok: robot + nama agen + jumlah server, tab server cukup ikon robot kecil + garis bawah warna agen). Tab server: tunggu prompt sebelum mengetik, gema pembungkus disembunyikan `term.js` dan diganti `perintah  # Agen`, baris agen tidak masuk riwayat shell (HISTCONTROL/zsh). Batasan: ConPTY bisa menggambar ulang baris pembungkus asli saat tab di-resize. Belum: uji SSH sungguhan. Rincian: [RENCANA-AGEN-AI.md](RENCANA-AGEN-AI.md) §0.4 |
| Installer 0.8.6 | ✅ dibuild | 2026-12-09: `dist/GoShell-0.8.6-Windows-x64-Setup.exe` (SHA-256 `ba2bfcb71be049bda24160b7f4ac6806e5eecfdedcc04d0a024b7801cacbd3ec`) dan `-arm64-Setup.exe` (`06ce2a084d8c8137fc851ea9a6b3e5ee6187767c61c27fe733d23c1bc15f30cc`); core 0.8.6 dibangun ulang, `goshell-bridge.exe` ikut paket. Belum dipasang/diuji dari installer; belum di-tag |

### v0.8.5 — Agen AI di terminal (fitur bawaan Windows; Linux & Android menyusul)
| Item | Status | Catatan |
|---|---|---|
| Rencana teknis agen AI v0.4 (CLI resmi + jembatan MCP ke tab server, kebijakan izin, konfigurasi agen tidak dibagikan ke Team, remote Android lewat SSH + jalur alternatif) | ✅ Windows diimplementasikan | [RENCANA-AGEN-AI.md](RENCANA-AGEN-AI.md) — rencana Linux & Android di §0.2; keputusan terbuka di §17 |
| **Agen AI** (aktif bawaan, dari eksperimen `eksperimen/agen-ai`, di-merge 2026-12-08): tab Claude Code / Codex / Antigravity, `goshell-bridge` MCP, alat daftar_server/jalankan/baca_layar/status_tab, persetujuan, kebijakan perintah | 🟡 terkompilasi; eksekusi teruji di tab WSL lokal, 189 kasus kebijakan lolos (88/88 tes C#) | Antigravity: bridge tersambung & entri MCP global dicabut saat tutup. Konfigurasi agen hanya di akun pengguna (tidak dibagikan ke Team); host Team tetap bisa dipakai agen. Tab agen + tab server yang diaksesnya berurutan dengan garis bawah warna agen; menu "Agen AI" di sidebar. `goshell-bridge.exe` (crate `bridge/`) ikut installer & Store lewat `scripts\build-bridge-windows.ps1`; matikan dengan `agentAi.enabled=false`. Belum: uji SSH sungguhan, uji paket MSIX (folder kerja agen di AppData tervirtualisasi), tampilan UI, agen memanggil alat (Claude ditolak kebijakan org, Codex perlu login ulang). Rincian: [RENCANA-AGEN-AI.md](RENCANA-AGEN-AI.md) §0.1 |
| **Perbaikan keamanan Agen AI** (hasil evaluasi 2026-12-09) | ✅ selesai, 88/88 tes C# (189 kasus kebijakan) | (1) perintah berisi karakter kontrol/Tab/Unicode tak terlihat ditolak sebelum dialog; (2) `Agent/SecretRedact.cs` menyaring kunci privat, token berformat dikenal, `kunci=nilai` rahasia, `mysql -p`, `define()` PHP, hash `/etc/shadow` dari output yang dikirim ke penyedia AI, `grep password` jadi sensitif; (3) kelas baru **tidak pasti** + deteksi `r''m`, `$(echo rm)`, `find -delete`, `xargs rm`, `kill 1`, isi `sh -c`/`xargs`/`find -exec` dinilai rekursif; (6) bridge harus turunan proses tab agen (token yang terbaca IDE Antigravity tidak bisa dipakai), entri MCP Antigravity hanya dicabut pemiliknya & sisa crash dicabut saat GoShell dibuka; (7) server Windows/perangkat jaringan ditolak (`tidak_didukung`) lewat OS terdeteksi atau uji shell POSIX. Diuji di app Debug (tab WSL & PowerShell lokal, `agy` sungguhan). Belum: larangan ssh lokal Codex/Antigravity, visibilitas Team, perintah multi-baris + stdin. Rincian: [RENCANA-AGEN-AI.md](RENCANA-AGEN-AI.md) §0.3 |
| Installer 0.8.5 | ✅ dibuild ulang | 2026-12-09 (dengan perbaikan keamanan Agen AI): `dist/GoShell-0.8.5-Windows-x64-Setup.exe` (SHA-256 `0319b182075ca79f0a1e3a8e748aee31bd0ef1b694b6230715948c9c8cd51f8e`) dan `-arm64-Setup.exe` (`ab4321a657cb7ad57faa39809e7b6eb42fa4a9e7c7f5e5373097ff29e82a53de`); `goshell-bridge.exe` ikut paket. Build 2026-12-08 (`4005…15b0` / `4dbe…27e5`) digantikan. Belum dipasang/diuji dari installer; belum di-tag |

### Belum dirilis (API Client ala Postman: folder, auth, script, WebSocket, runner data, impor YAML/HAR, body biner, mTLS — Windows saja)
| Item | Status | Catatan |
|---|---|---|
| **Folder bertingkat** (`Core/ApiFolders.cs`, `Views/ApiClientPage.cs`) | ✅ selesai | Jalur folder disimpan di field `Collection` yang sudah ada dengan pemisah `" / "` (mis. `SIMPEG / Auth / Token`), segmen pertama = koleksi. Tidak ada field baru, jadi data lama & platform lain tetap terbaca. Sidebar rekursif; menu folder: request baru, subfolder, jalankan semua (rekursif), ganti nama, pindahkan, ekspor, bagikan ke Team (hanya tingkat atas), hapus. Breadcrumb `›` |
| **Auth baru** (`Core/ApiAuth.cs`, `ApiClientModel.cs`) | ✅ selesai | **JWT** (HS/RS/ES 256/384/512, `iat`/`exp` otomatis, prefix header), **Cookie** (satu pasangan per baris), **Digest** & **NTLM** (lewat `CredentialCache`), **OAuth2**: client_credentials, password, authorization_code (+ **PKCE S256**, login di browser, redirect loopback) dan **refresh token otomatis** sebelum kirim bila token akan kedaluwarsa (≤ 30 detik) |
| **Script pre-request & tes** (`Core/ApiScripts.cs`, paket **Jint 4.18.2**) | ✅ selesai | Subset API Postman: `pm.environment`/`variables`/`collectionVariables`/`globals`, `pm.request`, `pm.response`, `pm.test`, `pm.expect` (chai-lite), `tests[...]`, `postman.setEnvironmentVariable`, CryptoJS-lite (MD5/SHA/HMAC/Base64), `btoa`/`atob`, `require('crypto-js'|'uuid')`, `console.log` tampil di tab Tes. Sandbox: tanpa akses CLR/berkas/jaringan, batas 5 detik, 64 MB, rekursi 256, 10 juta pernyataan. Script pre-request yang gagal menghentikan pengiriman dengan pesan jelas |
| **WebSocket** (`Core/ApiWebSocket.cs`) | ✅ selesai | URL `ws://`/`wss://` → panel pesan: hubungkan/putuskan, kirim teks (variabel di-resolve), log masuk/keluar/sistem (maks 1000, pesan biner tampil hex), JSON diformat. Handshake memakai header, auth, cookie, proxy & opsi SSL request. Script tidak dijalankan untuk WS |
| **Impor/ekspor Postman v2.1** | ✅ selesai | Ekspor folder bertingkat + event `prerequest`/`test` + auth digest/ntlm/jwt/oauth2. Impor: auth & script koleksi/folder diwariskan ke request (script digabung dengan penanda `// ---- nama ----`), `inherit` dihormati |
| **Collection Runner + berkas data** (`Core/ApiRunData.cs`, `Views/ApiClientPage.cs`) | ✅ selesai | Berkas data CSV (pemisah koma/titik koma/tab, kutip RFC 4180) atau JSON (array objek): satu iterasi per baris, kolomnya jadi `{{variabel}}` (prioritas: lokal script → data → environment) dan `pm.iterationData`; `pm.info.iteration`/`iterationCount` terisi. Pengaturan: jumlah iterasi (bawaan = jumlah baris, maks 10.000), jeda antar request, berhenti di kegagalan pertama. Hasil per iterasi + tes yang gagal, bilah progres, tombol Hentikan, ekspor laporan JSON. Request WebSocket dilewati |
| **Impor OpenAPI YAML, Swagger 2.0 & HAR** (`Core/ApiImporters.cs`, paket **YamlDotNet 16.3.0**) | ✅ selesai | YAML diubah ke JSON (anchor & merge key didukung; alias berlebihan dihentikan). OpenAPI 3.x/Swagger 2.0: variabel server, `host`/`basePath`, parameter path → `{{nama}}`, query/header dengan contoh (example/default/enum), contoh body dari skema & `$ref` (dengan pelindung siklus), form/multipart/biner, auth dari `security` (bearer, basic, digest, apiKey header/query/cookie, OAuth2, OpenID). HAR (DevTools): query terurai, header semu/hop dibuang, body JSON/form/multipart, folder per host. Pemilih berkas menerima `.json .yaml .yml .har` |
| **Body biner** | ✅ selesai | Jenis body *Biner*: isi berkas dikirim apa adanya, Content-Type ditebak dari ekstensi atau memakai header Content-Type pengguna. Ekspor/impor Postman `mode: file`; path berkas dari koleksi/berkas impor luar **tidak** disalin (keamanan) |
| Perbaikan: header Content-Type pengguna | ✅ | Sebelumnya header `Content-Type` yang ditulis pengguna diabaikan diam-diam (mis. `application/xml` pada body Raw tetap terkirim `text/plain`). Kini dipasang ke konten request (kecuali multipart, yang batasnya dibuat otomatis) |
| **mTLS (sertifikat klien)** (`ApiAuth.LoadClientCertificate`, tab Opsi) | ✅ selesai | PFX/P12 berpassword, atau PEM sertifikat + private key (terpisah/satu berkas, key terenkripsi didukung). Dipakai untuk HTTPS dan WebSocket `wss://`; tombol *Periksa sertifikat*; curl memakai `--cert/--key`. `StripSecrets` membuang path & password sertifikat |
| Rahasia | ✅ | `StripSecrets` (ekspor/bagikan) juga membuang refresh token OAuth, waktu kedaluwarsa, secret JWT, nilai cookie |
| Format data lintas platform | ✅ | Field baru (`JwtSecret`, `PreRequestScript`, `OAuthRefreshToken`, dll.) dipertahankan core `api_store.rs` & `_raw` Linux, jadi tidak hilang bila Linux menyimpan. Linux belum menampilkan/menjalankan fitur ini |
| Tes unit | ✅ | `GoShell.Tests/ApiFeatureTests.cs`: 5 folder, 8 auth (vektor jwt.io HS256, RFC 7636 PKCE, HMAC/MD5), 4 script/sandbox. `GoShell.Tests/ApiImportRunnerTests.cs`: CSV/JSON data, iterasi & laporan, `pm.iterationData`, YAML, OpenAPI 3, Swagger 2, HAR, mTLS PFX/PEM — total **80/80** lolos |
| Uji integrasi jaringan | ✅ | 2026-12-06, harness di luar repo terhadap server lokal 127.0.0.1: JWT, cookie, Digest (benar & salah), script pre-request/tes/console, pre-request gagal, OAuth2 client_credentials + password + refresh otomatis + pesan error, WebSocket (auth, subprotokol, teks/biner, close dari server), ekspor-impor Postman bolak-balik & pewarisan — **9/9 lolos**. Tambahan 2026-12-06: body biner & Content-Type, runner berkas data, mTLS (server TLS lokal yang mewajibkan sertifikat klien: PFX, PEM, tanpa sertifikat, password salah), impor YAML/Swagger/HAR — **13/13 lolos** |
| Belum diuji | 🟡 | Tampilan UI secara visual (termasuk dialog Runner baru, editor body biner, bagian mTLS), alur OAuth2 authorization_code di browser sungguhan, NTLM terhadap server Windows |
| Belum dikerjakan | ⬜ | SSE, CLI runner, gRPC, cakupan variabel bertingkat (koleksi/global terpisah), ekspor HAR |

---

### Belum dirilis (API Client: format data lintas platform di core Rust)
| Item | Status | Catatan |
|---|---|---|
| **Normalisasi `api_store_json` di core** (`core/src/api_store.rs`, `vault.rs` `api_store`/`set_api_store`) | ✅ selesai | Satu sumber kebenaran: setiap baca & simpan, core mengubah isi ke format kanonik (PascalCase, format `ApiStoreData`), memigrasi format lama GoShell Linux ≤ 0.8.2 (`collections[].requests[]`), memvalidasi struktur (JSON rusak → `CoreError::Invalid`), memangkas riwayat ke 50, dan **mempertahankan properti tak dikenal**. Signature UniFFI tidak berubah |
| Masalah yang diperbaiki | ✅ | Linux dulu menulis format sendiri ke field yang sama (sync last-writer-wins utuh) → Windows/Android melihat API Client kosong lalu menimpa data Linux, dan sebaliknya |
| Properti tak dikenal di C# (`Core/ApiStoreModel.cs`) | ✅ selesai | Kelas data API Client dipindah ke berkas sendiri + `[JsonExtensionData] Extra`, jadi field dari platform/versi lain tidak hilang saat Windows menyimpan. `StripSecrets` membuang `Extra` (bisa berisi rahasia yang tidak dikenali) |
| Berkas core identik di Linux | ✅ | `goshell-linux/crates/goshell-core/src/api_store.rs` wajib sama persis dengan `core/src/api_store.rs` selama kedua core belum disatukan (lihat `goshell-linux/CHANGELOG.md` & `docs/ARSITEKTUR-LINUX.md` §5) |
| Android | ⬜ tidak perlu diubah | Hanya membaca field ini; mendapat normalisasi otomatis begitu core Android dibangun ulang dari core ini. Fitur API client tidak direncanakan untuk Android |
| Tes | ✅ | Rust: 6 tes `api_store::tests` + `vault::tests::api_store_selalu_format_kanonik` (`cargo test --lib` 61/61). C#: 2 tes `GoShell.Tests/ApiStoreTests.cs` (55/55) |
| Uji sinkron end-to-end Windows ↔ Linux | 🟡 | Belum dilakukan |
| Build uji installer | ✅ | 2026-12-06: `dist\GoShell-0.8.5-Windows-x64-Setup.exe` (Release x64, SHA-256 `6a34d537ab95d5d5fad72a973191df947c57d368a652964f63133589da5ba600`). Versi 0.8.5 hanya diberikan lewat `-Version` saat build agar installer 0.8.4 yang sudah dirilis tidak tertimpa; `GoShell.csproj` masih `0.8.4`. DLL core x64 & ARM64 dibangun ulang (`build-core-windows.ps1`), binding tidak berubah |
| Pasangan Linux | ✅ | GoShell Linux **0.8.3** (`goshell-linux/dist-deb/GoShell_0.8.3_amd64.deb`) memuat core dengan `api_store.rs` yang sama |

---

### Belum dirilis (Redesign Halaman Team)
| Item | Status | Catatan |
|---|---|---|
| **Tata letak baru** (`Views/TeamPage.cs`) | ✅ selesai | Daftar team di kiri (peran, jumlah orang, lencana perlu tindakan) + Buat/Gabung; header team dengan status "Tersinkron x lalu", tombol Sinkronkan, menu ⋯ (undang, pengaturan, bubarkan/keluar) |
| Tab Ringkasan | ✅ selesai | 4 angka (anggota aktif, undangan, aset, usulan) yang bisa diklik, *Langkah awal* untuk team baru, *Perlu tindakan* (usulan, undangan belum dipakai, aset dengan rahasia, item milik anggota), isi team per jenis |
| Tab Aset | ✅ selesai | Pengganti dialog Kelola Aset: daftar penuh, filter jenis/grup/status (termasuk "dengan rahasia"), aksi massal, lencana perubahan, bilah "N perubahan belum disimpan" → Simpan & sinkronkan |
| Tab Anggota | ✅ selesai | Pencarian, avatar, tanggal bergabung, peran lewat dropdown (Ketua), aksi di menu ⋯, undangan menunggu dipisah dengan tombol Kode baru |
| Tab Usulan | ✅ selesai | Baru / Milik anggota, filter per anggota, Integrasikan semua (konfirmasi menyebut item berisi rahasia) |
| Tab Pengaturan | ✅ selesai | Informasi team, versi kunci enkripsi, hak akses peran, keamanan, zona berbahaya |
| Tampilan Anggota | ✅ selesai | Ringkasan, Aset team (baca-saja, dikelompokkan), Usulan saya, Pengaturan |
| Uji dengan Nextcloud sungguhan | 🟡 | Teruji di demo `GOSHELL_DEMO_TEAM=1`; logika core tidak berubah |

---

### Pembaruan v0.8.4 (SFTP Antar Server)
| Item | Status | Catatan |
|---|---|---|
| **Panel kiri bisa server** (`Core/SftpModel.cs`, `Views/SftpPage.cs`) | ✅ selesai | Pemilih di atas panel kiri: *PC ini* atau host mana pun (sesi SFTP kedua); panel kanan punya pemilih host sendiri. Navigasi, folder baru, ganti nama, chmod, hapus di kedua panel |
| **Transfer antar server** (`SftpModel.Relay`) | ✅ selesai | Tombol *Kirim* di kedua panel & seret-lepas antar panel. Data lewat PC ini: diunduh ke `%LOCALAPPDATA%\GoShell\sftp-relay\<acak>`, diunggah ke tujuan, folder sementara langsung dihapus (juga dibersihkan saat start). Kredensial tidak pernah dikirim ke server lain. Satu bilah progress (ambil 0–50%, kirim 50–100%), bisa dibatalkan, rute tampil di daftar transfer |
| Kunci vault menutup kedua sesi SFTP | ✅ selesai | `Sftp.DisconnectAll()` |
| Uji langsung | ✅ | Dua server SFTP lokal: berkas 8 MB (hash sama), folder bertingkat, dua arah; folder sementara kosong setelahnya. Demo: `GOSHELL_TEST_HOST2`, `GOSHELL_DEMO_SFTP_LEFT=1`, `GOSHELL_DEMO_RELAY=<nama>` (`<nama` = kanan → kiri) |

---

### Pembaruan v0.8.3 (Salinan Identik Satu Kartu)
| Item | Status | Catatan |
|---|---|---|
| **Kartu gabungan** (`Core/CopyGroups.cs`, `Core/AppModel.Copies.cs`) | ✅ selesai | Host/snippet/SSH key/port forward/DB yang isinya identik di pribadi & beberapa team tampil sebagai satu kartu dengan lencana semua sumber; isi beda tetap terpisah. Penyimpanan & enkripsi per team tidak berubah |
| Edit/hapus kartu gabungan | ✅ selesai | Memperbarui/menghapus semua salinan yang boleh ditulis (salinan sebagai anggota tidak disentuh); centang team di editor = team tempat salinan ada. 9 unit test (`GoShell.Tests/CopyTests.cs`) |
| Uji dengan team Nextcloud sungguhan | 🟡 | Teruji di demo (`GOSHELL_DEMO_COPIES=1`) & unit test |

---

### Pembaruan v0.8.2 (Lihat Kata Sandi Terverifikasi & Tombol Jendela)
| Item | Status | Catatan |
|---|---|---|
| **Ikon mata kata sandi wajib verifikasi** (`Core/RevealGuard.cs`, `vault.rs` `verify_password`) | ✅ selesai | Menggantikan tombol intip bawaan. Kata sandi dari vault (host, proxy, DB, JumpServer, passphrase, API Client Basic/OAuth/variabel rahasia) hanya tampil setelah **master password** atau **Windows Hello** (kunci vault bila aktif, selain itu kunci terpisah "GoShell verify"). Flyout di ikon mata (aman di dalam dialog) |
| Durasi tampil (Akun → Keamanan → *Lama kata sandi terlihat*) | ✅ selesai | 15 dtk–15 mnt (bawaan 1 menit); setelah habis semua kolom disembunyikan otomatis; dicabut saat vault dikunci; 5× salah = jeda 30 dtk; audit `secret.reveal` |
| Tombol jendela (min/max/close) | ✅ selesai | Tinggi disamakan dengan baris judul (`TitleBarHeightOption.Standard`) agar tidak menabrak bilah tab & tombol "+" |
| Uji Windows Hello pada ikon mata | 🟡 | Jalur master password teruji di demo; Windows Hello butuh PIN/sidik jari nyata |

---

### Pembaruan v0.8.1 (Tampilan Terminal & Installer Bertema GoShell)
| Item | Status | Catatan |
|---|---|---|
| **Sorot Otomatis** (`Assets/terminal/highlight.js`) | ✅ selesai | Mati/Ringan/Lengkap: log level, IP, tanggal, method & kode HTTP, URL, path, ukuran, hash. Hanya teks tanpa warna, mati di layar alternatif (vim/htop), escape sequence utuh walau terpotong. Per tab lewat menu Autocomplete. Tes `GoShell.Tests/highlight.test.js` (12 kasus, CI) |
| **Font terminal** (`Terminal/TerminalLook.cs`, `Assets/terminal/fonts`) | ✅ selesai | Font monospace terpasang + JetBrains Mono & JetBrains Mono Nerd Font bawaan (SIL OFL); Nerd Font jadi cadangan ikon prompt; ukuran, jarak baris, ketebalan, teks tebal lebih terang; Ctrl +/−/0 tersimpan |
| **Tema baru** (`TerminalThemes.cs`) | ✅ selesai | Neon, Kontras Tinggi, Hacker (fosfor hijau + pendar CRT); tema bawaan global untuk host bertema "Bawaan" |
| Kartu *Tampilan Terminal* (`Views/TerminalLookCard.cs`) | ✅ selesai | Di Akun, dengan pratinjau xterm langsung (`preview.html`) |
| **Installer bertema GoShell** (`installer/GoShell.iss`, `make_images.py`) | ✅ selesai | Inno Setup 6.7+: gaya gelap, panel logo # neon, teks Bahasa Indonesia, ringkasan di *Siap dipasang*. CI memperbarui Inno Setup |

---

### Pembaruan v0.8.0 (Diagram & Skema Database, GoCloud/Nextcloud)
| Item | Status | Catatan |
|---|---|---|
| **Diagram tersimpan** (`DbDiagramView.cs`, `Core/DbMeta.cs`) | ✅ selesai | Posisi, warna, grup (bingkai bernama), keterangan tabel & kolom per koneksi/database; disimpan di vault (`db_meta`) & ikut sync; klik ganda tabel untuk mengubah |
| Pembacaan skema massal (`Core/DbSchemaCapture.cs`) | 🟡 | PostgreSQL, MySQL/MariaDB, SQL Server: kolom, komentar, indeks, relasi dibaca per 40 tabel; fallback per tabel bila kueri katalog ditolak. **Teruji di SQLite**; server PG/MySQL/MSSQL sungguhan belum |
| **Ekspor** Kamus Data Word (`DocxWriter.cs`) & Markdown, DBML, DDL semua tabel | ✅ selesai | Unit test di `GoShell.Tests/SchemaTests.cs` |
| **Snapshot & Schema Diff** (`SchemaModel.cs`, `SchemaSnapshotStore.cs`) | ✅ selesai | Live ↔ snapshot / snapshot ↔ snapshot: tabel, kolom (tipe/null/default), indeks, relasi, PK; SQL migrasi per dialek target, DROP dikomentari |
| Teks "GoCloud" → "GoCloud/Nextcloud" | ✅ selesai | Aplikasi, README, kebijakan privasi (dokumen internal tetap "GoCloud") |

---

### Pembaruan v0.7.9 (Sync Team Dua Arah & Pencabutan Akses)
| Item | Status | Catatan |
|---|---|---|
| Sync Admin ↔ Ketua dua arah (`team.rs` `apply_master_bundle`) | ✅ selesai | Item baru Admin/Ketua tidak terhapus; versi lebih baru menang; toleransi jam 5 menit |
| Admin mengeluarkan anggota | ✅ selesai | Dikirim sebagai `remove_requests`; Ketua mencabut share, hapus berkas kunci & rotasi kunci |
| Pembersihan otomatis di anggota/Admin | ✅ selesai | Share hilang 3 sync berturut-turut → data team dihapus; Bubarkan Team: kembalikan ke pribadi / hapus aset + daftar kredensial untuk dirotasi |
| Kamus CLI: shortcut kustom | ✅ selesai | Perekam kombinasi tombol & notasi teks (Ctrl+T, Esc :wq Enter) |

---

### Pembaruan v0.7.8 (Cek Update Semua Distro & API Client Baru)
| Item | Status | Catatan |
|---|---|---|
| Cek pembaruan paket server (`server_info.rs`) | 🟡 | apt, dnf/yum, zypper, pacman, apk, xbps, FreeBSD pkg; umur data, update keamanan, deteksi reboot. Teruji dengan stub; server nyata (mis. AlmaLinux) belum |
| API Client: tampilan baru & perbaikan respons tertahan | ✅ selesai | Sidebar Koleksi/Riwayat/Environment, tab ala browser, JSON berwarna, pintasan keyboard |

---

### Pembaruan v0.7.3 – v0.7.7
| Versi | Isi |
|---|---|
| v0.7.7 | Perbaikan hasil evaluasi pengaman sudo, forwarding/X11 dimatikan untuk host team; paket MSIX Microsoft Store pertama |
| v0.7.6 | Pengaman auto-isi password sudo (`SudoGuard.cs`, 22 skenario tes) & pengaman data Team |
| v0.7.5 | Perbaikan sidebar ciut & toolbar tab responsif |
| v0.7.4 | Perbaikan salin/tempel blok terminal |
| v0.7.3 | Berbagi ke banyak team, sambung ulang terminal otomatis, urutan host terbaru |

---

### Pembaruan v0.7.2 (Watermark Logo Terminal Adaptif Tema & Menu Bantuan Lengkap)
| Item | Status | Catatan |
|---|---|---|
| **Watermark Logo `# GoShell` di Background Terminal** (`terminal.html`, `term.js`) | ✅ selesai | Latar `xterm.js` transparan (`allowTransparency: true`) dengan watermark SVG `# GoShell` halus di belakang teks yang otomatis menyesuaikan warna & kecerahan tema terminal aktif (gelap/terang) |
| **Menu Bantuan & Panduan Penggunaan** (`HelpDialog.cs`, `AboutDialog.cs`) | ✅ selesai | Tombol **Bantuan & Panduan** pada modal Tentang membuka panduan interaktif 11 bab berurutan (Syarat & Memulai, Hosts/SSH/JumpServer/VPN, Terminal/Broadcast/Auto-Sudo, Kamus CLI & Snippets, SFTP, Database Multi-Tab/DBX, API Client, Keychain & Forwarding, Cloud Sync & Team, Keamanan & Audit, serta Pintasan Keyboard) lengkap dengan pencarian cepat |

---

### Pembaruan v0.7.1 (Perbaikan Auto-Fill Sudo & Tampilan Fullname/Email Nextcloud SSO di Team)
| Item | Status | Catatan |
|---|---|---|
| Perbaikan deteksi prompt `sudo` (`TerminalSession.cs`) | ✅ selesai | Mendukung `[sudo]` bahasa Inggris & Indonesia, perintah `sudo` dari riwayat (panah atas) / paste / tab-complete, pembacaan password host terbaru, serta pelindung anti-loop bila `sudo` menolak password |
| Perbaikan tampilan Fullname/Email akun SSO Nextcloud di Team (`team.rs`, `Nextcloud.cs`, `TeamPage.cs`) | ✅ selesai | Bila `display-name` Nextcloud SSO sama dengan `loginName`, otomatis tampilkan `email`; kartu Team langsung menampilkan profil `fullname`/`email` terbaru |

---

### Pembaruan v0.7.0 (Profil Fullname/Email Nextcloud, Role Admin Team & Auto-Fill Password Sudo)
| Item | Status | Catatan |
|---|---|---|
| **Nama Tampilan Nextcloud (Fullname → Email)** (`core/src/sync.rs`, `Nextcloud.cs`, `AppModel.cs`) | ✅ selesai | Mengambil `display-name` & `email` dari `/ocs/v2.php/cloud/user`, menampilkan **Fullname** (atau **Email** bila kosong) di profil akun & otomatis menyegarkan akun yang sudah login |
| **Daftar Team Menampilkan Fullname / Email** (`core/src/team.rs`, `TeamPage.cs`) | ✅ selesai | Ketua & anggota Team menampilkan `display_name`/`email` (mengambil dari OCS Sharees API, `JoinAnnouncement`, & backfill otomatis saat sync) |
| **Role `Admin` pada Team** (`core/src/team.rs`, `TeamPage.cs`, `TeamUi.cs`) | ✅ selesai | Ketua Tim dapat menetapkan/mencabut peran **`Admin`** pada anggota aktif (`team_set_member_role`); **Admin** memiliki kewenangan penuh seperti Ketua Tim (kelola aset, undang anggota, review usulan, keluarkan anggota biasa), **kecuali tidak dapat menghapus Ketua Tim, tidak dapat menghapus Admin lain, dan tidak dapat membubarkan/menghapus Tim** |
| **Isi Otomatis Password `sudo`** (`TerminalSession.cs`, `InfoPages.cs`) | ✅ selesai | Mendeteksi perintah `sudo` + prompt password (`[sudo] password for ...:` / `Password:`), mengisi password host dari Vault secara otomatis (maks. 1× per perintah agar tidak loop, jeda 80ms anti-echo, dapat dimatikan di *Akun → Terminal*) |

---

### Pembaruan v0.6.2 (Cakupan Snippets Global/Per-Server & Perbaikan UI/UX)
| Item | Status | Catatan |
|---|---|---|
| **Snippets Global / Server Tertentu** (`SnippetsPage.cs`, `ShellPage.cs`) | ✅ selesai | Editor snippet mendukung pilihan **Global (Semua Server)** atau **Server Tertentu**; menu `Snippet ▾` di terminal otomatis menampilkan snippet yang cocok dengan server aktif |
| **Perbaikan UI/UX Sidebar, Tentang, Kamus CLI, Auto-Tutup Panel & Audit** | ✅ selesai | Hapus tombol `...` di footer Akun sidebar; modal Tentang tanpa judul `"Tentang"` & pengembang **`eLKhair Dev untuk Godigi`** tanpa link; perbaiki scrollbar horizontal Kamus CLI agar tidak menimpa chip kategori; auto-tutup panel **Kamus** & **Info Server** saat keluar dari tab terminal/host; tombol tutup `×` + **Hapus & Reset Log** pada banner Audit bermasalah |

---

### Pembaruan v0.6.1 (Header Ikon Ringkas & Layout Responsif Anti-Terpotong)
| Item | Status | Catatan |
|---|---|---|
| Header ikon ringkas & `WrapLayoutPanel` responsif (`Ui.cs`, `HostsPage.cs`, `DatabasePage.cs`) | ✅ selesai | Kontrol panjang (VPN, Filter Team, Grup/OS, Grid/List, Cek Update, Impor, Pratinjau File) diubah ke tombol ikon ringkas ber-tooltip + layout responsif otomatis turun baris saat jendela/layar sempit agar tidak pernah terpotong |

---

### Pembaruan v0.6.0 (Multi-Tab Database 2 Lapis, Impor DBX/TablePlus/Navicat/DBeaver/URI & Fitur DBX)
| Item | Status | Catatan |
|---|---|---|
| **Multi-Tab Database 2 Lapis** (`AppModel.DbWorkspaces` + `DbWorkspace.SubTabs`) | ✅ selesai | Lapis 1: buka banyak server/engine database sekaligus dalam tab sejajar + tombol `+ Koneksi` tanpa memutus tab aktif; Lapis 2: buka banyak tabel (`Ctrl+Klik` / klik kanan → *Buka di Tab Baru*) & banyak lembar `+ SQL` independen di dalam tiap koneksi |
| **Impor & Ekspor Koneksi Database** (`DbConnectionImporter.cs`) | ✅ selesai | Impor dari **Navicat `.ncx`** (XML + dekripsi password Navicat v12+ AES-128-CBC & v11 + auto-link SSH Tunnel), **TablePlus** (`Connections.plist` / `.tableplusconnection`), **DBX (`t8y2/dbx`) JSON**, **DBeaver (`data-sources.json`)**, **Connection URI / `.env`**, **Auto-Scan klien DB lokal**, serta Ekspor JSON koneksi DB |
| **Fitur Adopsi `t8y2/dbx`**: Destructive SQL Guard, Run Selected SQL, Visual `EXPLAIN` (+ deteksi *Full Table Scan*), Workspace Khusus Redis (`SCAN`, badge tipe, editor TTL & JSON), Impor Data CSV/JSON ke Tabel, Pratinjau File Lokal (`.csv`/`.json`/`.sqlite`), **Schema Diff Antar-Database** (+ generator `ALTER/CREATE`), Ekspor/Salin **Markdown Table & TSV (Excel)**, Inspektor **Indexes & Foreign Keys** di Struktur, serta **Inline Tambah Baris (Hijau)** | ✅ selesai | Terintegrasi di `DbWorkspace.cs`, `DatabasePage.cs`, dan `ResultGrid.cs` |

---

### Pembaruan v0.5.1 (Perbaikan Peluncur VPN FortiClient & GlobalProtect)
| Item | Status | Catatan |
|---|---|---|
| Perbaikan crash Electron `TraceLog` saat klik **Buka FortiClient** & peluncur **GlobalProtect** (`VpnDetector.cs`) | ✅ selesai | Set `WorkingDirectory` ke direktori instalasi VPN + injeksi ke awal `PATH` agar `LoadLibraryExW(LOAD_WITH_ALTERED_SEARCH_PATH)` pada `guimessenger64.node` selalu menemukan `utilsdll.dll` / `FCCryptDLL.dll` / `FortiVpnDll.dll`, pembersihan env `ELECTRON_RUN_AS_NODE` / `NODE_OPTIONS`, serta fallback otomatis UAC (`ERROR_ELEVATION_REQUIRED`) untuk WireGuard/OpenVPN |

---

### Pembaruan v0.5.0 (Integrasi JumpServer Gateway Koko, VPN FortiClient & GlobalProtect, serta Kamus CLI Interaktif)
| Item | Status | Catatan |
|---|---|---|
| JumpServer (Gateway Koko) Direct Login & Popup MFA/OTP | ✅ selesai | Validasi username Koko (`user#akun@ip`), regex `AskpassBroker` untuk username ber-`@`, popup UI kode MFA/OTP di Terminal (`AskpassBroker`) maupun SFTP/Database (`supply_next_otp` + `HostKeys.Connect`) |
| Sinkron / Impor Aset dari API JumpServer (`JumpServerClient.cs`) | 🟡 terkompilasi | Mendukung Login Akun (+ challenge MFA `/api/v1/authentication/mfa/challenge/`) & Private Token, membuat kartu Host per server tujuan via Koko port 2222 + kartu Menu Interaktif Koko |
| Detektor Live & Pengingat VPN **FortiClient** + **Palo Alto GlobalProtect** (`VpnDetector.cs`) | ✅ selesai | Badge status VPN live di header Hosts + tombol buka cepat klien VPN + pengingat sebelum connect bila VPN belum aktif |
| **Kamus CLI & Shortcut Interaktif** (Menu Sidebar `Kamus CLI` + Panel Cepat `Kamus` di kanan atas Terminal `Ctrl+Shift+K`) | ✅ selesai | 90+ referensi terkurasi per kelompok (Nano, Vim, Shortcut Bash, Ubuntu & Root, Paket, Service & Log, Jaringan & Firewall, Disk & Memori, Docker, DB & Git, Keamanan/CSIRT), pencarian instan, Favorit `★`, tambah kamus kustom, **Kirim Shortcut langsung ke editor Nano/Vim aktif**, **Tempel**, atau **Jalankan ↵** |

---

### Pembaruan v0.4.0 (Paritas Fitur Termius, TablePlus/Navicat, Postman, Team & Enterprise Security)
| Item | Status | Catatan |
|---|---|---|
| Keamanan: Cegah pencurian file lokal saat impor Postman (`formdata` file `src` dikosongkan), `CopySecret` (anti *Clipboard History* `Win+V` + auto-clear), Auto-Lock saat idle & `Win+L`, Mode Anti-Intip (`WDA_EXCLUDEFROMCAPTURE`), rotasi 5 backup lokal terenkripsi (`vault.goshell.bak1..5`) | ✅ selesai | Di `vault.rs`, `MainWindow.xaml.cs`, `Ui.cs`, `InfoPages.cs`, `ApiClientModel.cs` |
| SSH ala Termius: Impor massal `~/.ssh/config` (termasuk `IdentityFile` & `ProxyJump`) + CSV, Parameter dinamis `{{nama=bawaan}}` pada Snippets, Auto-Reconnect eksponensial pada Port Forwarding | 🟡 terkompilasi | Di `SshImporter.cs`, `HostsPage.cs`, `SnippetsPage.cs`, `TunnelManager.cs` |
| Database ala TablePlus/Navicat: Inline Edit sel (klik 2×) + Hapus Baris + Staging & Pratinjau SQL (`Ctrl+S`), Klik Header Kolom untuk Sort (`ASC/DESC`), Saved Queries + menu Tabel, Ekspor SQL Dump penuh, Filter tabel live di Diagram ERD | 🟡 terkompilasi | Di `DbWorkspace.cs`, `ResultGrid.cs`, `DatabasePage.cs`, `DbDiagramView.cs` |
| API Client & Team: Engine `SocketsHttpHandler` (native `socks5://`), OAuth 2.0 Token Helper, Mode Body GraphQL, Variabel dinamis (`{{$guid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}`), Secret Variable masking + Impor/Ekspor Postman Environment, Multi-Koleksi API di dialog Kelola Aset Team + tombol Kode Baru / Batalkan undangan | 🟡 terkompilasi | Di `ApiClientModel.cs`, `ApiClientPage.cs`, `TeamPage.cs` |

---

### Pembaruan v0.3.2 (Perbaikan Editor SFTP & Penguatan Keamanan hasil Audit)
| Item | Status | Catatan |
|---|---|---|
| Perbaikan Editor SFTP bawaan hanya menampilkan baris pertama | ✅ selesai | Set `AcceptsReturn = true` sebelum `editor.Text` + normalisasi newline CRLF untuk `TextBox` WinUI 3 (`SftpPage.cs`, `ApiClientPage.cs`, `DatabasePage.cs`) |
| Proteksi eksekusi file remote pada SFTP "Buka (Aplikasi Bawaan)" & pembersihan `sftp-edit` | ✅ selesai | Ekstensi executable/script berbahaya (`.exe`, `.bat`, `.ps1`, `.vbs`, `.msi`, dll.) dialihkan ke dialog `Buka dengan…`; folder sementara `sftp-edit` dibersihkan otomatis saat `Open` & `Lock` |
| Hardening WebView2 Preview HTML di API Client & pembatasan ukuran snapshot Riwayat | ✅ selesai | `IsScriptEnabled = false`, blokir popup/navigasi eksternal di `ApiClientPage.cs`; pangkas body > 8 KB pada snapshot riwayat di `ApiClientModel.cs` |
| Validasi hostname pada `PortForward` & `DbConnection` di bundle Team (`core/src/team.rs`) | ✅ diuji | `validate::check_hostname` pada `apply_master_bundle` & `team_decide_proposal` |
| Cache lokal hasil Cek Update Paket Server (`host-updates.json`) | ✅ selesai | Badge jumlah paket tetap tampil saat aplikasi dibuka kembali (`HostUpdates.cs`) |

---

### Pembaruan v0.3.1 (Perbaikan HTTP 429 Nextcloud & API Client Lengkap ala Postman)
| Item | Status | Catatan |
|---|---|---|
| Perbaikan Nextcloud WebDAV HTTP 429 (`TooManyRequests`) | ✅ diuji | Hash-diff skip untuk `data.goshell`/`member.goshell` (hemat `PUT` & 3× `MKCOL`), lazy fetch `keys/<hash>.json` hanya saat rotasi epoch, skip `/shares/pending` saat tidak ada anggota pending, tangani HTTP 429 + `Retry-After` (`CoreError::RateLimited`), hentikan retry saat 401/429 di `TeamSyncAll`, interval auto-sync 5 menit + jitter 0–30 detik, debounce simpan API Client 15 detik |
| API Client: Impor/Ekspor Postman v2.1 & OpenAPI 3.0 (`.json`), Multi-Tab, Cari & Duplikat, Riwayat (50 entri) | 🟡 terkompilasi | Di `ApiClientModel.cs` & `ApiClientPage.cs` |
| API Client: Body `multipart/form-data` (Upload File), Auto-ekstrak Variabel JSON Path → `{{var}}`, Opsi SSL/Timeout & Proxy/Tunnel SOCKS5 GoShell | 🟡 terkompilasi | SSL terverifikasi secara default (`AllowInsecureSsl = false`) |
| API Client: Cookie Jar otomatis + Tab Cookies, Preview HTML/Gambar & Simpan File Biner, Assertions + Collection Runner, Generator Kode 6 bahasa (cURL/Python/JS/Go/C#/PHP), Bagikan Koleksi API ke Team | 🟡 terkompilasi | Terenkripsi E2E di bundle team (`team_set_api_shared` / `team_api_bundles`) dengan opsi hapus rahasia |

---

### Pembaruan v0.3.0
| Item | Status | Catatan |
|---|---|---|
| Upgrade .NET 10 LTS (`net10.0-windows10.0.22621.0`, `global.json`, `release.yml`) | ✅ terkompilasi | Migrasi dari .NET 9 (EOL) ke .NET 10 LTS (dukungan s.d. Nov 2028) |
| Perbaikan bug broadcast (filter balasan otomatis terminal + SGR mouse + pengecualian F3) | ✅ selesai | Di `term.js` & `TerminalSession.cs` |
| Default `https://` pada dialog login Nextcloud/GoCloud | ✅ selesai | Pengguna langsung melengkapi domain lengkapnya |
| Cek update paket seluruh server + badge penanda di kartu host (`check_server_updates`) | 🟡 terkompilasi | v0.7.8: `apt`, `dnf`/`yum` (cache sistem → unduh metadata, baris terpotong, hitung keamanan via updateinfo), `zypper` (+ patch keamanan), `pacman` (`checkupdates`), `apk`, `xbps`, `pkg` FreeBSD; umur data paket & badge "Data lama", "Cek gagal" (tersimpan), "Tidak didukung"; reboot: `reboot-required`, `needs-restarting -r`, `zypper needs-rebooting`, modul kernel terhapus; batas waktu 170 dtk. Diuji dengan manajer paket tiruan di busybox (WSL), belum di server asli |
| Editor SFTP bawaan (`Edit di GoShell…`) + `Buka dengan…` / app bawaan (auto-upload saat simpan) | 🟡 terkompilasi | Dilengkapi strip pantau file aktif di halaman SFTP |
| Visualisasi Database: ERD (Crow's Foot), UML Class, Alur/BPMN, Ringkas + Ekspor PNG/SVG/PDF & Mermaid | 🟡 terkompilasi | Introspeksi Foreign Key (`foreign_keys()`) untuk Postgres, MySQL/MariaDB, SQL Server, SQLite |
| Fitur Database ala Navicat/TablePlus: Ekspor JSON/SQL INSERT, lihat DDL, Tambah Baris + pratinjau SQL, Impor `.sql`, Format SQL | 🟡 terkompilasi | Di `DatabasePage.cs` & `DbWorkspace.cs` |
| Menu baru **API Client** ala Postman (koleksi, environment `{{var}}`, Auth Bearer/Basic/API Key, Body JSON/Raw/Form, Pretty/Raw/Headers, impor & salin cURL) | 🟡 terkompilasi | Tersimpan terenkripsi di Vault & ikut tersinkron |

---

### Pembaruan v0.2.2 (Team & Google OAuth loopback)
| Item | Status | Catatan |
|---|---|---|
| Login Google OAuth loopback (`http://127.0.0.1:<port>`) + PKCE + state + timeout per koneksi | ✅ diuji | Diuji langsung dengan akun Google Drive; hapus token usang & skema URL lama |
| Core Team (`core/src/team.rs`, schema 3 = `SCHEMA_TEAM`; sejak core 1.2.0 `VAULT_SCHEMA = 4` fase A): Ed25519 + X25519 + kode undangan Argon2id + OCS Share API Nextcloud | ✅ diuji | Tes unit kripto + tes E2E `tests/team_nextcloud.rs` (create, invite, join, `strip_secrets`, tanpa `known_hosts`, usulan integrasi vs biarkan milik member, keluarkan member + rotasi kunci epoch 2) |
| UI Windows: halaman Team, filter Pribadi/Team di Hosts, badge & opsi Team di HostEditor | 🟡 terkompilasi | Belum diuji manual terhadap server Nextcloud produksi (GoCloud) |
| Team lewat Google Drive | ⬜ menyusul | Ditunda ke versi berikutnya (scope `drive.appdata` tidak dapat dibagikan) |

---

## Ringkasan v0.1.0 – v0.2.0

> Build: core Rust lulus `cargo test` (23 tes unit + tes integrasi, termasuk **end-to-end `tests/ssh_server.rs`**
> terhadap server SSH/SFTP uji berbasis russh — tanpa Docker).
> App Windows **terkompilasi** (x64, .NET 9.0.321, 0 error) dan installer x64 berhasil dibuat.
> Uji manual 2026-11-21: app terbuka, vault dibuat lewat onboarding, audit log terbentuk;
> askpass diuji 6 kasus (host tujuan & key sesi dijawab; jump host, OTP, key lain ditolak).
> Uji UI 2026-11-21: halaman Audit (filter, status integritas, deteksi baris dihapus), ganti master password
> (password salah ditolak, sukses tercatat di audit), opsi TLS di editor DB (peringatan saat validasi dimatikan).
> Uji E2E 2026-11-21 (server uji `cargo run --example uji_sshd`): core — host baru ditolak lalu dipercaya, kunci
> berubah ditolak, key/password/password salah, OTP tidak dijawab password, hostname berbahaya ditolak, SFTP penuh,
> path traversal server jahat ditolak, proxy SOCKS5/HTTP. App — dialog fingerprint OpenSSH (setuju & tolak),
> known_hosts bersama terminal↔SFTP, password lewat askpass, shell, port forwarding (-L), SFTP & jebakan ditolak,
> audit + ekspor CSV.
> Uji E2E lanjutan: app lewat proxy SOCKS5 (log proxy mencatat koneksi; ProxyCommand hanya berisi path exe + %h %p)
> dan lewat jump host (-J) dengan password jump terpisah — dialog fingerprint jump muncul, kedua login berhasil.
> Askpass jump diuji 7 kasus (tiap host hanya dapat password miliknya; nama host sama + password beda → ditolak).
> Belum diuji: TLS PostgreSQL (Docker Desktop di PC ini gagal start;
> `scripts/test-docker.ps1` + `tests/ssh_docker.rs` sudah disiapkan tetapi belum pernah dijalankan), riwayat perintah
> lewat ketikan sungguhan, sync Google Drive, build ARM64.

## Rebrand & fondasi

| Item | Status | Catatan |
|---|---|---|
| Nama, AppId installer, folder data, nama exe/DLL | ✅ | AppId baru `{B2F0C7A4-3E59-4C1D-8A6B-5D9E2F41C7E3}` |
| Format vault `GOSH` v2 (parameter KDF di header) | ✅ | `core/src/crypto.rs` |
| Hapus macOS, website, promo, donasi, data kontak pembuat asli | ✅ | |
| Logo/ikon sementara | ✅ | `Assets/logo.png`, `goshell.ico` (bisa diganti) |
| OAuth Client ID diisi saat build | 🟡 | `-p:GoogleClientID=` / secret CI `GOSHELL_GOOGLE_CLIENT_ID` |
| Sync Nextcloud (Login Flow v2, WebDAV, If-Match, cabut app password) | ✅ | Diuji terhadap server tiruan: login, unggah vault terenkripsi (`GOSH`), pulihkan di perangkat baru, putuskan + cabut. ✅ Diuji langsung ke gocloud.gorontaloprov.go.id (Nextcloud 34.0.5, 2026-11-21): login, buat vault, unggah, pulihkan di perangkat kedua (host muncul) |

## Perbaikan keamanan (RANCANGAN §7)

| # | Item | Core | App Windows |
|---|---|---|---|
| 1 | Sertifikat host di-pin seperti kunci biasa | ✅ (kode; server uji tidak memakai sertifikat host) | — |
| 2 | Path traversal SFTP | ✅ ditolak terhadap server jahat (E2E) | ✅ ditolak di UI, folder tujuan tetap kosong |
| 3 | TLS DB terverifikasi default, CA kustom, tanpa fallback plaintext | ✅ (kompilasi; uji integrasi belum) | ✅ toggle validasi, CA PEM (ketik/file), peringatan |
| 4 | Argument injection hostname | ✅ `validate_host`, dipanggil saat simpan (E2E) | ✅ `--` sebelum tujuan (terlihat di command line ssh.exe) |
| 5 | Injeksi `ProxyCommand` | ✅ validasi host proxy; proxy SOCKS5/HTTP diuji E2E | ✅ parameter via environment, diuji lewat proxy SOCKS5 |
| 6 | Error known_hosts ≠ diterima | ✅ host baru & kunci berubah ditolak (E2E) | ✅ `StrictHostKeyChecking=ask` |
| 7 | Password ke jump host / OTP | ✅ keyboard-interactive (E2E) | ✅ askpass terarah + password jump host sendiri (diuji 13 kasus & koneksi -J sungguhan) |
| 8 | OAuth macOS `state` | N/A | — |
| 9 | Checksum rilis & updater | ✅ `verify_release_signature` (Ed25519/SSHSIG), diuji dengan tanda tangan `ssh-keygen` asli | ✅ updater di dalam app Windows **dihapus** (pembaruan lewat Store atau unduh manual); CI tetap menandatangani `SHA256SUMS.txt`; Actions di-pin SHA |
| 10 | Rahasia di riwayat perintah | — | 🟡 filter C# & JS (regex teruji di .NET dan Node) |
| 11 | Windows Hello hanya dialog (kunci vault mentah di Credential Manager) | — | ✅ kunci vault dibungkus AES-GCM dengan kunci dari tanda tangan KeyCredential (TPM); format lama dihapus otomatis; dialog Hello dipaksa tampil di depan. Diuji: aktifkan → blob `GSH2` 96 B → buka vault dengan Hello |
| 12 | Askpass: prompt server bisa menyebut host lain | — | ✅ prompt dicocokkan utuh; diuji 12 kasus termasuk 6 serangan (jump host menyisipkan host tujuan, host mirip, passphrase lewat KI) |
| 13 | Rahasia di environment ssh.exe | — | ✅ broker askpass lewat named pipe (`CurrentUserOnly`) + token per sesi yang dicabut saat selesai; password proxy juga lewat broker. Diuji E2E: login password & key ber-passphrase ke server uji |
| 14 | Private key mentah di file sementara | ✅ `session_key_pem` (unit test) | ✅ file sesi terenkripsi passphrase sekali pakai; diuji: `ssh-keygen -y` tanpa passphrase ditolak, login key berhasil. Ditemukan & diperbaiki: OpenSSH memotong path di prompt jadi 100 karakter |
| 15 | `Ui.Open` menjalankan skema apa pun | — | ✅ hanya http/https; folder lewat `OpenFolder` |
| 16 | URL Nextcloud `StartsWith` / `server` dari respons | — | ✅ asal & path dasar dicocokkan persis; `server` lain ditolak |
| 17 | Rahasia tetap ada di record yang dihapus | ✅ tombstone dibersihkan saat hapus, merge & buka vault (unit test) | — |
| 18 | X11 trusted tanpa peringatan tegas | — | ✅ konfirmasi saat diaktifkan + peringatan di editor |
| 19 | Rekaman sesi teks polos | ✅ `recording_key` | ✅ `.gslog` AES-256-GCM, penampil & ekspor (dengan peringatan), rotasi per ukuran, hapus otomatis per umur/total, masa simpan audit log bisa diatur, rekaman teks lama dienkripsi otomatis. Diuji: berkas tanpa teks polos, dekripsi di penampil, hapus file 40 hari, migrasi `.log` → `.gslog`. Rotasi per ukuran belum diuji E2E |

## Windows 0.2 (core bersama dengan Android)

| Perubahan | Status | Catatan uji |
|---|---|---|
| Core diambil dari branch `android` (038c13c): TLS rustls, sync di core, known_hosts di vault, skema vault 2, ShellSession | ✅ | 37 unit + 5 integrasi lulus (termasuk sync Nextcloud tiruan & known_hosts vault) |
| TLS MySQL/MariaDB tidak lagi panic (rustls) | 🟡 | Uji TLS lokal di core lulus; belum diuji ke server DB sungguhan |
| Sync GoCloud/Google memakai `Vault.sync` core; `push_replace` baru untuk ganti master password | ✅ | E2E app → server tiruan: Login Flow v2, unggah vault `GOSH` |
| known_hosts tersimpan di vault & ikut sync; ssh.exe memakai `%LOCALAPPDATA%\GoShell\known_hosts` (diekspor dari vault); host baru dari terminal dibawa ke vault (FileSystemWatcher); hanya baris baru yang diimpor sehingga host terhapus tidak hidup lagi | ✅ | E2E: terima fingerprint di dialog → muncul di Known Hosts; hapus → tidak kembali |
| Halaman Known Hosts dari vault + peringatan konflik + impor `~/.ssh/known_hosts` (migrasi otomatis sekali) | ✅ | — |
| `VaultTooNew`: pesan "perbarui GoShell" | ✅ | — |
| Build debug dengan `GOSHELL_DATA_DIR` memakai target Credential Manager & kunci Hello terpisah (tidak menyentuh kredensial asli) | ✅ | Ditemukan saat uji: instance uji sempat memakai/menimpa kredensial GoCloud asli |
| **Wajib:** pasang Windows 0.2 di semua perangkat sebelum memakai Android (0.1 membuang known_hosts di vault skema 2) | ⚠️ | — |

## Fitur v0.1 tambahan (UI & operasional)

| Fitur | Status | Catatan uji |
|---|---|---|
| Menu kiri ciut/lebar (Ctrl+Shift+B, diingat) | ✅ | Diuji di app |
| Status online host: ping ICMP dan/atau TCP ke port SSH (Pengaturan → Hosts, bawaan mati) | ✅ | Diuji: host uji online (hijau), host demo tak terjangkau (merah); host lewat jump/proxy ditandai "tidak dicek langsung" |
| Info sesi aktif di kartu host + pilihan buka sesi aktif / sesi baru | ✅ | Diuji di app |
| Deteksi OS saat connect → tag otomatis ("Ubuntu 24.04") + kelompokkan per OS | ✅ | Diuji ke server Ubuntu 24.04 sungguhan: OS terdeteksi, tag & ikon "Ub", grup OS |
| Ikon host: default / otomatis sesuai OS / ikon tertentu / gambar — global + per host | ✅ | Validasi ikon di core (unit test); tampilan diuji |
| SSH key: pasang ke server (`install_public_key`, seperti ssh-copy-id) + host langsung memakai key | ✅ | Diuji ke server Ubuntu sungguhan: key terpasang, login dengan `-i` key sesi terenkripsi tanpa password; anti-injeksi komentar (unit test) |
| Onboarding: GoCloud sebagai pilihan utama; Windows Hello otomatis aktif setelah vault dibuat/dipulihkan (bila tersedia) | ✅ | — |
| Sync GoCloud + Google bersamaan (gabung semua, unggah ke yang tertinggal) | 🟡 | Jalur GoCloud diuji sebelumnya; Google menunggu OAuth Client ID |
| Kartu Database: teks panjang diberi "…" + tooltip, tinggi kartu cukup | ✅ | Diuji di app |
| Logo baru (G + prompt) | ✅ | `apps/windows/GoShell/Assets/logo.png`, `goshell.ico` |
| Penulisan vault di-fsync sebelum rename | ✅ | — |

## Fitur baru (RANCANGAN §8)

| Fitur | Core | App Windows |
|---|---|---|
| Verifikasi fingerprint host | ✅ `UnknownHostKey`, `known_hosts_trust`, `key_fingerprint` (E2E) | ✅ dialog OpenSSH via askpass: setuju & tolak diuji, keputusan masuk audit (`hostkey.trusted/rejected`); 🟡 dialog jalur core (SFTP/DB) belum tampil karena host sudah dipercaya lewat terminal |
| Ganti master password | ✅ `change_password`, `adopt_remote` | ✅ dialog di Akun → Keamanan (diuji lokal); 🟡 alur `KeyMismatch`/`adopt_remote` saat sync & pembaruan kunci Windows Hello belum diuji dengan Google Drive |
| Opsi TLS per koneksi DB | ✅ `tls_verify`, `tls_ca_pem` | ✅ editor koneksi (diuji tampilan) |
| Audit log & ekspor CSV | ✅ `enable_audit`, `audit`, `audit_entries`, `audit_export_csv` | ✅ halaman Audit, ekspor CSV (UTF-8 BOM), event sesi/SFTP/host key (diuji); 🟡 event sync/update belum diuji |
| Pengaturan riwayat perintah | — | ✅ toggle + hapus riwayat; 🟡 filter rahasia belum diuji lewat ketikan sungguhan (regex teruji) |

## Temuan yang sudah ditutup

| Temuan | Penyelesaian |
|---|---|
| Subproses `-J` tanpa opsi GoShell (StrictHostKeyChecking, known_hosts) | `-J` diganti `ProxyCommand` eksplisit `ssh -o StrictHostKeyChecking=ask ... -W %h:%p -- <jump>`; jump host bisa memakai key sendiri. Diuji di app: kunci jump masuk known_hosts GoShell, file asli tidak berubah |
| Jalur core (SFTP/DB/info server) tanpa jump host | `SshTarget.jump` (`JumpTarget`) + kanal direct-tcpip; host key jump & tujuan diverifikasi. Diuji E2E (`ssh_server.rs` [8]) dan SFTP lewat jump di app |

## Terminal

| Fitur | Status |
|---|---|
| Mode terminal Linux (PuTTY/Termius), bawaan aktif | ✅ diuji: blok = salin, klik kanan = tempel, Ctrl+C tidak menyalin (diteruskan ke shell), Ctrl+Shift+C menyalin; klik tengah = tempel, Shift + klik kanan = menu |
| Konfirmasi tempel multi-baris (pratinjau, tombol bawaan Batal) | ✅ diuji |
| Mode gaya Windows Terminal (toggle Akun → Terminal) | 🟡 terkompilasi |
| Rekam sesi ke file (per sesi lewat menu tab/terminal, atau semua sesi otomatis; teks bersih atau mentah; penanda merah di tab; tercatat di audit) | ✅ rekam otomatis diuji (teks bersih benar); 🟡 rekam manual via menu & mode mentah belum diklik |
| Split pane (2–4 panel; berdampingan/atas-bawah; panel aktif lewat klik; menu tab) | ✅ 2 panel diuji (split, pindah fokus, ubah susunan); 🟡 grid 3–4 panel belum diuji |
| Broadcast / multi-exec (panel split atau semua sesi tersambung; konfirmasi + penanda oranye; audit) | ✅ diuji: ketikan masuk ke kedua panel saat aktif, hanya panel aktif saat mati |
| SFTP ikut folder terminal (OSC 7; menu tab "Buka SFTP di <folder>") | ✅ diuji: `cd` di terminal → panel server SFTP pindah folder; 🟡 baris pengaturan OSC 7 untuk bash/zsh (opsi "Lacak folder terminal", bawaan mati) belum diuji di shell Linux sungguhan |
| X11 forwarding per host (`ssh -Y`, DISPLAY bawaan localhost:0.0, deteksi X server + notifikasi) | ✅ diuji: `-Y` terkirim, ssh mengaktifkan forwarding, notifikasi saat X server tidak ada; 🟡 menampilkan aplikasi grafis belum diuji (butuh X server + server Linux) |
| Telnet (menu + → Telnet…; ECHO/SGA/NAWS/TTYPE; peringatan tanpa enkripsi; audit) | ✅ diuji terhadap `scripts/test-telnet.py`: negosiasi benar (NAWS 126x42, TTYPE XTERM-256COLOR), input/output OK |
| Serial/COM (menu + → Serial (COM)…; baud, 8N1/7E1/…, flow control) | ✅ dialog tanpa port diuji; 🟡 koneksi serial sungguhan belum diuji (PC ini tidak punya port COM) |
| Telnet/serial sebagai host tersimpan | ⬜ belum (dibuka langsung dari menu) |
| Pengganti Zmodem: upload/download lewat SFTP ke folder kerja terminal (menu terminal & tab, seret-lepas file ke terminal) | ✅ upload via menu diuji (masuk ke folder kerja `/jebakan`); download via dialog diuji (file biasa terunduh, nama berbahaya ditolak); 🟡 seret-lepas file dari Explorer belum diuji (alat uji tidak bisa menyeret dari Explorer) |
| Zmodem (rz/sz) sungguhan | ❌ tidak didukung: ConPTY Windows tidak meneruskan data biner Zmodem; butuh backend SSH native (keputusan: diganti upload/download SFTP) |

## Langkah berikutnya

1. Uji pembacaan skema & Schema Diff ke server PostgreSQL / MySQL / SQL Server sungguhan (staging).
2. Uji Windows Hello pada ikon mata kata sandi dan cek update paket di server nyata (mis. AlmaLinux).
3. Installer ARM64 0.8.x belum dibuat ulang (installer x64 terbaru: 0.8.2).
4. Rilis Store berikutnya: sertakan pembaruan otomatis in-app versi Store (`StoreContext`) — lihat bagian Microsoft Store di README.
5. Uji TLS PostgreSQL: `scripts/test-docker.ps1` (butuh Docker Desktop yang berfungsi).
6. Agen AI di terminal: putuskan hal terbuka di `docs/RENCANA-AGEN-AI.md` §17, lalu mulai tahap 1 (core `ai_policy`/`ai_store`).

## Cara menguji ulang

```powershell
cd core; cargo test
```

```powershell
cargo run --example uji_sshd -- $env:TEMP\uji-root
```

Server uji: 127.0.0.1:2222 (target) dan :2223 (jump), login `uji` / `UjiPassword123`;
folder `/jebakan` berisi nama file berbahaya. App debug: set `GOSHELL_TEST_HOST=uji@127.0.0.1:2222`,
`GOSHELL_TEST_PW`, `GOSHELL_TEST_KNOWN_HOSTS` + `GOSHELL_KNOWN_HOSTS` (file sementara), `GOSHELL_DATA_DIR`, `GOSHELL_DEMO=1`.
