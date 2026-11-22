# Pemberitahuan

GoShell diturunkan dari **Djie Shell** karya Adjie Kurniawan
(<https://github.com/masadjie/djie-shell>, commit `1d12589`, versi 0.3.0), dirilis dengan lisensi MIT.
Pemberitahuan hak cipta dan izin asli dipertahankan di berkas `LICENSE`.

## Perubahan utama terhadap Djie Shell

- Identitas baru: nama, AppId installer, folder data, format vault (`GOSH` v2), ikon.
- Aplikasi macOS, website, video promo, halaman donasi, dan data kontak pembuat asli tidak disertakan.
- OAuth Client ID Google Djie Shell **tidak** dipakai; GoShell memakai client sendiri yang diisi saat build.
- Perbaikan keamanan dan fitur baru: lihat `docs/RANCANGAN.md` §7–§8 dan `docs/STATUS.md`.

## Komponen pihak ketiga

- xterm.js & addon-fit (MIT) — `apps/windows/GoShell/Assets/terminal/LICENSE-xterm.txt`
- Termux `terminal-emulator` 0.118.0 (Apache License 2.0, dipakai apa adanya) dan `terminal-view` 0.118.0
  (Apache License 2.0, **disalin dan diubah** di `apps/android/app/src/main/java/id/my/elkhair/goshell/termview/`:
  paket diganti, `TerminalSession` diganti `TermSession` untuk sesi SSH, keyboard tanpa pembelajaran) —
  <https://github.com/termux/termux-app>, teks lisensi: `apps/android/LICENSE-termux-Apache-2.0.txt`.
- Crate Rust dan paket NuGet sesuai lisensi masing-masing (lihat `core/Cargo.lock`, `GoShell.csproj`).
