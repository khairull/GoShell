# Pemberitahuan

GoShell untuk Linux (Debian & Ubuntu) adalah bagian dari ekosistem resmi **GoShell** (`id.my.elkhair.goshell`),
kompatibel penuh dengan Vault `GOSH` v2 (`VAULT_SCHEMA = 3`) pada GoShell Desktop (Windows) dan GoShell Android.

GoShell diturunkan dari **Djie Shell** karya Adjie Kurniawan
(<https://github.com/masadjie/djie-shell>, commit `1d12589`, versi 0.3.0), dirilis dengan lisensi MIT.
Antarmuka Tauri 2 + Svelte 5 diadaptasi dari cabang pengembangan Rust/Tauri GoShell dengan peningkatan penuh ke
skema Vault v3, fitur Team Nextcloud, SudoGuard, Sorot Otomatis, dan Kamus CLI interaktif.
Pemberitahuan hak cipta dan izin asli dipertahankan di berkas `LICENSE`.

## Perubahan utama pada GoShell Linux

- Identitas resmi Linux: `id.my.elkhair.goshell`, paket `.deb` (`goshell`), penyimpanan XDG Base Directory (`~/.local/share/goshell`, `~/.config/goshell`, `~/.local/state/goshell`, `$XDG_RUNTIME_DIR/goshell`).
- Mesin SSH terminal, SFTP, tunnel database, dan port forwarding menggunakan `russh` murni di Rust dengan dukungan `$SSH_AUTH_SOCK` dan X11 forwarding Linux.
- Penyimpanan kredensial cloud menggunakan Secret Service D-Bus (`libsecret` / GNOME Keyring / KWallet) dengan fallback terenkripsi lokal, terminal lokal menggunakan POSIX PTY (`$SHELL` / `/bin/bash`), dan serial menggunakan `/dev/ttyUSB*` / `/dev/ttyACM*`.

## Komponen pihak ketiga

- `@xterm/xterm` & addon (MIT)
- JetBrains Mono & JetBrains Mono Nerd Font (SIL Open Font License 1.1) — `public/fonts/`
- Crate Rust dan paket npm sesuai lisensi masing-masing (`Cargo.lock`, `package-lock.json`).
