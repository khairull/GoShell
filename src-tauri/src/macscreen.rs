//! macOS: beri tahu antarmuka saat layar Mac dikunci (⌃⌘Q, pojok aktif, tidur dengan sandi, ganti pengguna cepat),
//! supaya vault ikut dikunci bila preferensi "Kunci vault saat layar Mac dikunci" aktif.
//!
//! Sumbernya notifikasi terdistribusi `com.apple.screenIsLocked` yang dikirim loginwindow. Observer didaftarkan di
//! thread utama (dipanggil dari `setup`), sehingga blok dijalankan oleh run loop utama aplikasi.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotification, NSString};
use tauri::{AppHandle, Emitter, Runtime};

pub const SCREEN_LOCKED: &str = "com.apple.screenIsLocked";
pub const EVENT: &str = "os-screen-locked";

pub fn watch<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
        let _ = app.emit(EVENT, ());
    });
    let name = NSString::from_str(SCREEN_LOCKED);
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: tanpa objek pengirim dan antrean (blok dijalankan di thread yang mengirim notifikasi, yaitu run loop
    // utama); blok hanya memegang AppHandle yang Send + Sync.
    let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&name), None, None, &block) };
    // Observer berlaku selama aplikasi hidup
    std::mem::forget(observer);
}
