# Rancangan fitur Skrinsut + Laporan Agen AI

Status: **tahap 1–3 selesai di Windows** (2026-12-14, belum dirilis) — lihat §11. Tahap 4 (Linux/Android) belum. Linux & Android di §9.

## 1. Tujuan

- Satu tombol **kamera** di bagian atas jendela (title bar) yang selalu ada di **semua menu**: Hosts, Terminal, SFTP,
  Database (termasuk diagram), API Client, Port Forwarding, Team, Audit, Logs, Agen AI, dll.
- Skrinsut disimpan **terenkripsi** di perangkat, bisa dilihat, diberi catatan, disalin, diekspor, dan dihapus.
- Skrinsut terpilih bisa dijadikan **laporan** oleh Agen AI (Claude Code / Codex / Antigravity) — misalnya laporan
  pekerjaan, laporan insiden, atau bukti perubahan — tanpa pengguna menyalin gambar secara manual.

Bukan tujuan: rekaman video, berbagi ke Team, sinkron antar perangkat (lihat §8).

## 2. Pengalaman pengguna

### 2.1 Tombol kamera di title bar

Ikon kamera (``) di title bar, kiri dari tombol jendela. Klik = **skrinsut cepat** sesuai konteks; panah kecil di
sebelahnya membuka menu:

| Pilihan | Isi | Pintasan |
|---|---|---|
| Skrinsut tampilan ini | Area konten halaman aktif (tanpa sidebar) | `Ctrl+Shift+S` |
| Skrinsut seluruh jendela | Termasuk sidebar & tab | `Ctrl+Shift+Alt+S` |
| Skrinsut terminal aktif | Hanya area terminal tab aktif + **teks layar** (lihat §3.2) | — (klik kamera saat di Terminal) |
| Salin ke clipboard | Skrinsut tampilan ini, langsung ke clipboard (tetap disimpan) | — |
| Galeri skrinsut… | Membuka galeri (§2.3) | — |
| Buat laporan dengan Agen AI… | Galeri dalam mode pilih + formulir laporan (§5) | — |

Setelah mengambil: kilatan singkat + toast "Skrinsut tersimpan · Tambah catatan · Buka galeri". Catatan opsional (satu
baris) disimpan bersama skrinsut dan ikut dikirim ke agen sebagai keterangan gambar.

Di menu klik kanan terminal ditambah "Skrinsut terminal" agar sejajar dengan "Rekam sesi ke file".

### 2.2 Perlindungan saat mengambil

- Kolom kata sandi yang sedang ditampilkan (fitur "lihat kata sandi") **disembunyikan dulu** sebelum ditangkap, lalu
  ditampilkan lagi. Dialog yang memuat rahasia (mis. kunci privat terbuka) membatalkan skrinsut dengan pesan.
- Teks terminal yang ikut disimpan (§3.2) disaring `SecretRedact` seperti output untuk agen.
- Gambar tidak bisa disaring otomatis; karena itu galeri punya alat **samarkan area** (§2.3) dan setiap ekspor/kirim ke
  agen menampilkan peringatan.

### 2.3 Galeri skrinsut

Dialog seperti `RecordingsDialog`: kisi gambar mini, dikelompokkan per hari, filter per menu/server.
Per item: lihat ukuran penuh, edit catatan, **samarkan area** (seret kotak → diburamkan permanen pada salinan baru),
potong, salin ke clipboard, ekspor PNG (peringatan: tidak terenkripsi), hapus. Pilih banyak → "Buat laporan…".

Pengaturan di **Akun → Penyimpanan log** (kartu yang sama dengan rekaman sesi): masa simpan skrinsut (bawaan 90 hari),
batas total folder (bawaan 1 GB), mode cepat (salin ke clipboard otomatis: aktif/tidak).

## 3. Teknis penangkapan (Windows)

### 3.1 Gambar

Jalur utama, **tanpa kapabilitas/izin baru** (sama di installer dan Store): GoShell hanya memotret jendelanya sendiri,
jadi cukup merender ulang isinya:
- Halaman XAML: `RenderTargetBitmap` atas elemen yang diminta (konten / seluruh jendela).
- Area **WebView2** (terminal xterm.js, diagram DB, pratinjau) tampil kosong di `RenderTargetBitmap`, jadi tiap WebView2
  yang terlihat ditangkap terpisah dengan `CoreWebView2.CapturePreviewAsync` lalu ditempel di posisinya.
- Skrinsut terminal saja: langsung `CapturePreviewAsync` dari WebView2 tab aktif.

**Windows.Graphics.Capture tidak dipakai** (keputusan 2026-12-14). Untuk build Store (punya identitas paket) API itu butuh
kapabilitas `uap11:Capability` `graphicsCaptureProgrammatic` (membuat capture item dari jendela tanpa pemilih) dan
`graphicsCaptureWithoutBorder` (tanpa bingkai kuning, Windows 11). Keduanya kapabilitas umum, bukan restricted, jadi
tidak perlu alasan khusus seperti `runFullTrust` — tetapi tunduk pada izin privasi Windows "Screenshots and screen
recording" (bisa ditolak pengguna/kebijakan organisasi) dan bingkai kuning tetap muncul di Windows 10. Jalur di atas
menghindari semua itu. Fallback terakhir bila perlu: `PrintWindow(hwnd, PW_RENDERFULLCONTENT)` atas jendela sendiri
(Win32, juga tanpa kapabilitas) — diverifikasi dulu apakah WebView2 ikut tertangkap.

### 3.2 Terminal: gambar + teks

Untuk skrinsut terminal juga disimpan **teks layar yang terlihat** (bukan seluruh scrollback) lewat jalur yang sama
dengan `baca_layar` agen (`AgentRead` → `term.js`), dirapikan & disaring `SecretRedact`. Manfaat: agen bisa mengutip
perintah/output secara akurat (tidak perlu OCR), dan laporan bisa menampilkan blok kode selain gambar. Metadata: label
server (bukan host/IP), tab, ukuran kolom×baris, tema.

### 3.3 Berkas

Folder `<DATA_DIR>\local\screenshots\yyyy-MM\`. Satu skrinsut = satu berkas **`.gsshot`**:

```
header : "GSSH" | ver:1 | fileId:16                                   (21 byte)
blok i : len:u32 LE | nonce:12 | ciphertext | tag:16                  (AES-256-GCM, AAD = header | i)
         blok 0 = JSON { v:1, waktu, menu, sumber: "tampilan"|"jendela"|"terminal", server?, tab?, catatan?,
                         lebar, tinggi, teks? (terminal, tersaring) }
         blok 1 = PNG
```

Kunci per berkas = HMAC-SHA256(`recording_key`, `"GoShell gsshot file" | fileId)` — sama polanya dengan `.gslog`,
jadi skrinsut hanya terbuka dengan vault yang sama dan tidak ada kunci baru di vault. Metadata di blok terpisah agar
galeri bisa membaca daftar tanpa mendekripsi gambar. Dua blok utuh (bukan potongan
seperti `.gslog`) karena ukurannya kecil (PNG ±100–600 KB). Gambar mini untuk galeri dibuat saat dibuka (tidak disimpan
tak terenkripsi). Penghapusan otomatis memakai `LogMaintenance` yang sudah ada (umur & batas total).

## 4. Integrasi Agen AI

### 4.1 Alat MCP baru (bridge `goshell-bridge`)

| Alat | Parameter | Hasil | Persetujuan |
|---|---|---|---|
| `daftar_skrinsut` | `sejak?`, `menu?`, `server?`, `maks` (≤ 50) | id, waktu, menu, sumber, server (label), catatan, ada_teks | Tidak (hanya metadata) |
| `ambil_skrinsut` | `id[]` (≤ 20) | per id: `path` PNG di folder kerja agen, catatan, teks terminal tersaring | **Ya**, sekali per panggilan, daftar gambar ditampilkan |

`ambil_skrinsut` mendekripsi PNG ke `<LocalDir>\agent\<agen>\skrinsut\<id>.png` (folder kerja agen yang sudah ada).
CLI agen membaca berkas gambar itu dengan alat bacanya sendiri (Claude Code, Codex, dan Gemini CLI mendukung gambar).
Dialog persetujuan menyebut bahwa **gambar akan dikirim ke layanan AI agen** (Anthropic/OpenAI/Google) — sama seperti
output perintah. Folder `skrinsut` di folder kerja agen dihapus saat tab agen ditutup.

`ambil_skrinsut` dipakai saat pengguna meminta agen secara bebas (mis. "buat laporan dari skrinsut tadi pagi").
Agen **tidak** bisa mengambil skrinsut baru sendiri pada tahap 1 (mencegah agen memotret halaman berisi rahasia tanpa
sepengetahuan pengguna). Usulan tahap 2: alat `skrinsut_terminal` untuk tab server milik agen saja, dengan persetujuan.

### 4.2 Alur "Buat laporan dengan Agen AI"

1. Pengguna memilih skrinsut di galeri → **Buat laporan…**.
2. Formulir singkat: jenis laporan (Pekerjaan / Insiden / Perubahan / Bebas), judul, catatan tambahan, format keluaran
   (**Markdown + HTML** bawaan; DOCX/PDF bila agen mampu), agen yang dipakai (bawaan: agen terakhir).
3. Formulir = persetujuan pengguna (peringatan: gambar & teks dikirim ke layanan AI agen). GoShell sendiri membuat folder
   `<Dokumen>\GoShell\Laporan\<tanggal>-<judul>\` berisi `gambar\NN-<id>.png` (urut waktu) dan `bahan.md` (metadata,
   catatan, teks terminal), menulis `TUGAS-LAPORAN.md` (templat §5) di folder kerja agen, lalu membuka tab agen baru
   dengan prompt awal satu baris ("kerjakan TUGAS-LAPORAN.md") dan `--add-dir <folder laporan>` (Claude Code, Codex,
   Antigravity `-i`). Agen tidak perlu `ambil_skrinsut` di alur ini, jadi tidak ada persetujuan kedua.
4. Agen menulis `laporan.md` dan `laporan.html` (gambar dirujuk relatif ke `gambar/`) ke folder laporan.

Folder laporan **tidak terenkripsi** (memang untuk dibagikan) — formulir menampilkan peringatan ini.

### 4.3 Laporan tanpa AI (cadangan)

Tombol "Laporan sederhana" di formulir yang sama: GoShell sendiri membuat `laporan.html` (judul, waktu, daftar gambar +
catatan + teks terminal) tanpa agen. Berguna bila CLI agen tidak terpasang atau data tidak boleh ke layanan AI.

## 5. Templat laporan (prompt awal agen)

Struktur bawaan per jenis, dalam Bahasa Indonesia:
- **Pekerjaan:** ringkasan, server/aplikasi terkait, langkah yang dikerjakan (urut waktu, tiap langkah merujuk gambar),
  hasil, tindak lanjut.
- **Insiden:** ringkasan, dampak, kronologi (dari waktu skrinsut), bukti (gambar + kutipan teks terminal), dugaan
  penyebab, penanganan, rekomendasi.
- **Perubahan:** tujuan, kondisi sebelum, perubahan yang dilakukan, kondisi sesudah, verifikasi, rencana rollback.

Agen diminta tidak menyalin rahasia yang mungkin tetap terlihat di gambar dan menandai gambar yang perlu disamarkan.

## 6. Keamanan & audit

- Penyimpanan terenkripsi, kunci dari vault; vault terkunci → tombol kamera nonaktif dengan tooltip "Buka vault dulu".
- Audit: `screenshot.take` (menu, sumber), `screenshot.view`, `screenshot.redact`, `screenshot.export`,
  `screenshot.delete`, `ai.screenshot.list`, `ai.screenshot.read` (id + agen), `report.create` (jenis, jumlah gambar,
  folder). Tidak mencatat isi gambar/teks.
- Tidak ada skrinsut otomatis/berkala.
- Perlindungan §2.2 diuji untuk: lihat kata sandi host/DB, dialog ekspor kunci, halaman Akun saat mengubah kata sandi.

## 7. Komponen yang dipakai ulang

`recording_key` (vault), pola enkripsi & `LogMaintenance` (`SessionRecorder.cs`), `RecordingsDialog` (pola galeri),
`AgentHub` (alat MCP, persetujuan, `AgentRead`), `SecretRedact`, `AgentLauncher` (tab agen + prompt awal), audit.

## 8. Format data sinkron & Team

**Tidak ada perubahan vault / schema / `TeamBundle`.** Skrinsut dan laporan bersifat lokal per perangkat, sama seperti
rekaman sesi. Bila nanti skrinsut perlu ikut sinkron, itu fitur terpisah (berkas besar tidak cocok di vault).

## 9. Linux & Android

Format `.gsshot` dan templat laporan dipakai sama di ketiga platform. Usulan: enkripsi/dekripsi `.gsshot` ditulis di
**core Rust** (`shot.rs`, fungsi baru, tanpa mengubah API lama) agar ketiga aplikasi identik — sejalan dengan rencana
penyatuan core (SARAN §3.2). Windows boleh mulai dengan C# lalu pindah ke core, asal format sama.

- **Linux (Tauri + Svelte):** tombol kamera di header aplikasi. Penangkapan: jendela sendiri lewat crate `xcap`
  (X11/Wayland) atau, untuk terminal, kanvas xterm.js dari webview. Laporan Agen AI menunggu port Agen AI ke Linux
  (RENCANA-AGEN-AI §0.2); sebelum itu tersedia "Laporan sederhana" (§4.3).
- **Android:** tombol kamera di app bar. Penangkapan view sendiri (`PixelCopy` atas window aplikasi). Tidak ada agen
  lokal; laporan sederhana + bagikan lewat share sheet. Verifikasi interaksi dengan `FLAG_SECURE` bila dipakai.

## 10. Hal yang diverifikasi sebelum implementasi

1. `RenderTargetBitmap` + `CapturePreviewAsync` di build Store (MSIX) dan installer: posisi tempel WebView2 tepat,
   termasuk saat ada dialog/flyout terbuka (popup XAML dirender terpisah).
2. Hasil tangkap WebView2 (terminal, diagram) tajam pada skala DPI 125–200 %.
3. CLI agen membaca PNG dari folder kerja: Claude Code (`Read`), Codex (`-i`/alat gambar), Antigravity/Gemini.
4. Ukuran prompt awal dengan 20 gambar + teks terminal masih wajar.

## 11. Tahapan

| Tahap | Isi |
|---|---|
| 1 | Tombol kamera + pintasan, tangkap tampilan/jendela/terminal, `.gsshot`, galeri (lihat, catatan, salin, ekspor, hapus), pengaturan & pembersihan, audit |
| 2 | Alat MCP `daftar_skrinsut`/`ambil_skrinsut` + alur "Buat laporan dengan Agen AI" + laporan sederhana |
| 3 | Samarkan & potong di galeri, `skrinsut_terminal` untuk agen (dengan persetujuan) |
| 4 | Linux & Android (§9), `.gsshot` di core bersama |

### 11.3 Hasil tahap 3 (Windows, 2026-12-14)

Kode: `Core/ImageEdit.cs` (murni, diuji: `PixelRect`, `Redact` = isi warna padat — bukan blur/pikselasi yang bisa
ditebak, `Crop`, `EditedCopy`), `Views/ShotEditDialog.cs` (tombol "Samarkan / potong…" di penampil: seret kotak, mode
Samarkan/Potong, Urungkan, Reset; hasil selalu **salinan baru** terenkripsi; teks terminal bawaan tidak ikut ke salinan;
opsi hapus yang asli), `Screenshots.DecodePixels/EncodePng`, field meta baru `asal`, `disamarkan`, `agen` (opsional,
pembaca lama mengabaikannya). Alat MCP `skrinsut_terminal` (`tab_id` milik agen, `alasan`, `catatan`): dialog
persetujuan → `Screenshots.TakeForAgentAsync` menyimpan ke galeri (ditandai nama agen, tanpa flyout) dan menyalin PNG ke
folder skrinsut agen; tab yang sedang diambil alih pengguna ditolak. Audit `screenshot.redact`, `ai.screenshot.take`.
Perbaikan tahap 1: tombol kamera di title bar didaftarkan sebagai area klik (`InputNonClientPointerSource` passthrough) —
sebelumnya tidak bisa diklik setelah tab terminal dibuka.

Teruji: `ImageEditTests` (3 tes; total C# 106/106); app Debug demo: agen `demo-shell` menjalankan perintah di `wsl-lokal`
lalu `skrinsut_terminal` → PNG + teks tersaring, skrinsut tampil di galeri "diambil agen", `tab_id` asing ditolak;
penyunting: satu area disamarkan + dipotong → salinan 1016×359 bertanda "ada area disamarkan · salinan dari …".
**Belum diuji:** dialog persetujuan `skrinsut_terminal` tanpa persetujuan otomatis; DPI > 100 %.

### 11.2 Hasil tahap 2 (Windows, 2026-12-14)

Kode: `Agent/AgentHub.Shots.cs` (alat `daftar_skrinsut` — saring `sejak`/`menu`/`server`/`maks` — dan `ambil_skrinsut`,
PNG ke `LocalDir\agent\<agen>\skrinsut\<token8>\`, dihapus saat agen dihentikan/tab ditutup, sisa sesi lama dibersihkan
saat tab agen berikutnya dibuka), `AgentApproval.AskShots` (daftar gambar + peringatan layanan AI), `Core/ReportBuilder.cs`
(bahan, tugas agen, laporan sederhana MD/HTML; tanpa WinUI), `Views/ReportDialog.cs` (formulir), mode pilih di galeri
(tombol "Buat laporan…" dan menu kamera "Buat laporan dari skrinsut…"), `AgentLauncher.AgentStart` (prompt awal +
`--add-dir`). Petunjuk agen (CLAUDE.md/AGENTS.md) menyebut kedua alat baru. Audit: `ai.screenshot.list`,
`ai.screenshot.read` (termasuk penolakan), `report.create`.

Teruji: tes C# `ReportBuilderTests` (3 tes; total 103/103); app Debug demo: `demo-shell` + bridge memanggil
`daftar_skrinsut` (semua & saring menu), `ambil_skrinsut` (2 PNG valid + teks terminal tersaring, id salah ditolak),
folder PNG agen terhapus saat tab ditutup; galeri mode pilih → formulir → "Laporan sederhana" menghasilkan folder
`gambar\`, `bahan.md`, `laporan.md`, `laporan.html`. **Belum diuji:** peluncuran agen sungguhan dengan prompt awal dan
`--add-dir` (Claude Code/Codex/Antigravity) — akan mengirim data ke layanan AI, jadi diuji pengguna sendiri; dialog
persetujuan `ambil_skrinsut` hanya diuji lewat persetujuan otomatis demo.

### 11.1 Hasil tahap 1 (Windows, 2026-12-14)

Kode: `Core/ShotFile.cs` (format, tanpa WinUI, ikut proyek tes), `Core/Screenshots.cs` (penangkapan, clipboard,
pembersihan), `Views/ScreenshotsDialog.cs` (galeri), `Terminal/TerminalSession.Shot.cs` + `term.js` `shotText` (teks
viewport), tombol kamera di `MainWindow` (kolom title bar di luar elemen seret), pengaturan di Akun → Penyimpanan log
(`shots.retentionDays` 90, `shots.maxTotalMb` 1024, `shots.autoCopy`), pembersihan lewat `LogMaintenance.Run`. Audit:
`screenshot.take`, `screenshot.delete`, `screenshot.export`, `screenshot.cleanup`.

Teruji: tes C# `ShotFileTests` (4 tes: bolak-balik, kunci lain/berkas diubah ditolak, simpan & tulis ulang catatan,
pembersihan); app Debug demo: kamera di Hosts, `Ctrl+Shift+S` di terminal PowerShell (teks `password=…` tersamar
`***`), diagram ERD Database, catatan dari flyout, galeri & penampil. Batasan: dialog/flyout yang sedang terbuka tidak
ikut terpotret (`RenderTargetBitmap` tidak merender popup); samarkan & potong menunggu tahap 3; DPI > 100 % belum diuji.

## 12. Keputusan terbuka (dengan usulan)

- Pintasan `Ctrl+Shift+S` di terminal: **diputuskan ditangkap GoShell** (skrinsut terminal; `Ctrl+Shift+Alt+S` = seluruh
  jendela). Terminal tidak bisa membedakan Ctrl+Shift+S dari Ctrl+S, dan tanpa penangkapan xterm mengirim Ctrl+S (XOFF)
  yang membekukan output; Ctrl+S biasa tetap diteruskan ke shell.
- Masa simpan bawaan 90 hari & batas 1 GB — mengikuti pola rekaman sesi.
- Lokasi laporan `Dokumen\GoShell\Laporan` (bisa diubah di pengaturan).
