//! Menu bar macOS berbahasa Indonesia. Menggantikan menu bawaan Tauri (berbahasa Inggris, dengan "Close Window" ⌘W
//! yang menutup seluruh aplikasi satu jendela ini).
//!
//! Item bawaan sistem (Salin/Tempel/Undo, Sembunyikan, Keluar, Layar Penuh) memakai `PredefinedMenuItem` agar
//! ⌘C/⌘V/⌘Z/⌘Q bekerja di WKWebView. Item milik GoShell dikirim ke antarmuka sebagai event `goshell-menu`
//! (isi: id tanpa awalan, mis. `settings`).
//!
//! Pintasan yang sudah ditangani antarmuka (⌘T, ⌘W, ⌘K, ⌘⇧L, …) sengaja tidak dipasang di menu, supaya satu tombol
//! tidak dijalankan dua kali.

use tauri::menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Runtime};

const PREFIX: &str = "goshell-menu:";


pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let item = |id: &str, label: &str, accel: Option<&str>| {
        MenuItem::with_id(app, format!("{PREFIX}{id}"), label, true, accel)
    };
    let sep = || PredefinedMenuItem::separator(app);
    let pkg = app.package_info();
    let about = AboutMetadata {
        name: Some(pkg.name.clone()),
        version: Some(pkg.version.to_string()),
        copyright: app.config().bundle.copyright.clone(),
        ..Default::default()
    };

    // ⌘, adalah pintasan Pengaturan standar macOS (tidak dipakai antarmuka)
    let settings = item("settings", "Pengaturan…", Some("CmdOrCtrl+,"))?;
    let updates = item("updates", "Periksa Pembaruan…", None)?;
    let app_menu = Submenu::with_items(
        app,
        pkg.name.clone(),
        true,
        &[
            &PredefinedMenuItem::about(app, Some("Tentang GoShell"), Some(about))?,
            &sep()?,
            &settings,
            &updates,
            &sep()?,
            &PredefinedMenuItem::services(app, Some("Layanan"))?,
            &sep()?,
            &PredefinedMenuItem::hide(app, Some("Sembunyikan GoShell"))?,
            &PredefinedMenuItem::hide_others(app, Some("Sembunyikan yang Lain"))?,
            &PredefinedMenuItem::show_all(app, Some("Tampilkan Semua"))?,
            &sep()?,
            &PredefinedMenuItem::quit(app, Some("Keluar dari GoShell"))?,
        ],
    )?;

    let terminal = item("new-terminal", "Shell Lokal Baru", None)?;
    let lock = item("lock", "Kunci Vault", None)?;
    let file_menu = Submenu::with_items(app, "Berkas", true, &[&terminal, &sep()?, &lock])?;

    // Judul "Edit" dipertahankan: macOS menambahkan Dikte & Emoji otomatis ke menu berjudul Edit
    let edit_menu = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, Some("Batalkan"))?,
            &PredefinedMenuItem::redo(app, Some("Ulangi"))?,
            &sep()?,
            &PredefinedMenuItem::cut(app, Some("Potong"))?,
            &PredefinedMenuItem::copy(app, Some("Salin"))?,
            &PredefinedMenuItem::paste(app, Some("Tempel"))?,
            &PredefinedMenuItem::select_all(app, Some("Pilih Semua"))?,
        ],
    )?;

    let view_menu = Submenu::with_items(
        app,
        "Tampilan",
        true,
        &[&PredefinedMenuItem::fullscreen(app, Some("Layar Penuh"))?],
    )?;

    // Tanpa "Tutup Jendela" ⌘W: GoShell satu jendela, jadi ⌘W akan menutup aplikasi beserta semua sesi.
    // ⌘W di halaman terminal menutup tab (ditangani antarmuka).
    let window_menu = Submenu::with_items(
        app,
        "Jendela",
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some("Minimalkan"))?,
            &PredefinedMenuItem::maximize(app, Some("Perbesar"))?,
        ],
    )?;
    window_menu.set_as_windows_menu_for_nsapp()?;

    let help = item("help", "Panduan GoShell", None)?;
    let help_menu = Submenu::with_items(app, "Bantuan", true, &[&help])?;
    help_menu.set_as_help_menu_for_nsapp()?;

    Menu::with_items(
        app,
        &[&app_menu, &file_menu, &edit_menu, &view_menu, &window_menu, &help_menu],
    )
}

/// Id event antarmuka untuk item menu GoShell, `None` untuk item sistem.
pub fn ui_event(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX)
        .filter(|s| ["settings", "updates", "new-terminal", "lock", "help"].contains(s))
}

pub fn on_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if let Some(id) = ui_event(event.id().as_ref()) {
        // Jendela bisa sedang disembunyikan (tombol tutup); item menu GoShell selalu memunculkannya
        crate::show_main(app);
        let _ = app.emit("goshell-menu", id);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hanya_item_goshell_yang_diteruskan() {
        assert_eq!(super::ui_event("goshell-menu:settings"), Some("settings"));
        assert_eq!(super::ui_event("goshell-menu:help"), Some("help"));
        assert_eq!(super::ui_event("goshell-menu:lain"), None);
        assert_eq!(super::ui_event("settings"), None);
    }
}
