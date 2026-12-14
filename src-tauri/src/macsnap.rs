//! macOS: potret isi webview GoShell sendiri ke PNG untuk fitur Skrinsut (docs RENCANA-SKRINSUT §9).
//!
//! Memakai `WKWebView takeSnapshotWithConfiguration:` — WebKit merender ulang halaman milik aplikasi ini, jadi tidak
//! butuh izin "Screen Recording" (ScreenCaptureKit/CGWindowList sengaja tidak dipakai). Kanvas xterm.js ikut
//! terpotret karena dirender WebKit sendiri.
//!
//! Dipanggil kode Skrinsut bersama: `screenshots::snap::snapshot_webview` → [`snapshot_png`], `copy_png` → [`copy_png`].

use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPasteboard, NSPasteboardTypePNG};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSDictionary, NSError, NSString};
use objc2_web_kit::{WKSnapshotConfiguration, WKWebView};
use tauri::{Runtime, WebviewWindow};

pub use crate::screenshots::snap::SnapRect;

/// Area valid: ukuran positif, terbatas, dan tidak lebih dari 16384 point per sisi.
fn rect_valid(r: &SnapRect) -> bool {
    [r.x, r.y, r.width, r.height].iter().all(|v| v.is_finite())
        && r.width >= 1.0
        && r.height >= 1.0
        && r.width <= 16384.0
        && r.height <= 16384.0
}

type Reply = Arc<Mutex<Option<tokio::sync::oneshot::Sender<Result<Vec<u8>, String>>>>>;

fn reply(slot: &Reply, result: Result<Vec<u8>, String>) {
    if let Some(tx) = slot.lock().unwrap().take() {
        let _ = tx.send(result);
    }
}

/// NSImage hasil potret → PNG (resolusi penuh layar Retina, mengikuti representasi bitmap terbesar).
fn png_of(image: &NSImage) -> Result<Vec<u8>, String> {
    let tiff = image
        .TIFFRepresentation()
        .ok_or("Potret webview tidak dapat dibaca")?;
    let rep = NSBitmapImageRep::imageRepWithData(&tiff).ok_or("Potret webview tidak dapat dibaca")?;
    let props = NSDictionary::<NSString, AnyObject>::new();
    // SAFETY: kamus kosong bertipe kunci properti NSBitmapImageRep yang benar
    let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }
        .ok_or("Potret webview gagal dikodekan ke PNG")?;
    Ok(png.to_vec())
}

/// Potret webview jendela `window` (seluruhnya, atau `rect` saja) ke PNG. Berjalan di thread utama lewat
/// `with_webview`; hasil dikembalikan lewat completion handler WebKit (batas waktu 10 detik).
pub async fn snapshot_png<R: Runtime>(window: &WebviewWindow<R>, rect: Option<SnapRect>) -> Result<Vec<u8>, String> {
    if rect.as_ref().is_some_and(|r| !rect_valid(r)) {
        return Err("Area skrinsut tidak valid".into());
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let slot: Reply = Arc::new(Mutex::new(Some(tx)));
    let outer = slot.clone();
    window
        .with_webview(move |pw| {
            let Some(mtm) = MainThreadMarker::new() else {
                return reply(&outer, Err("Potret webview harus di thread utama".into()));
            };
            // SAFETY: di macOS `inner()` adalah WKWebView milik jendela ini, hidup selama jendela ada; closure ini
            // dijalankan Tauri di thread utama.
            let view: &WKWebView = unsafe { &*(pw.inner() as *const WKWebView) };
            let config = unsafe { WKSnapshotConfiguration::new(mtm) };
            unsafe {
                config.setAfterScreenUpdates(true);
                if let Some(r) = rect {
                    config.setRect(CGRect::new(CGPoint::new(r.x, r.y), CGSize::new(r.width, r.height)));
                }
            }
            let done = outer.clone();
            let handler = RcBlock::new(move |image: *mut NSImage, error: *mut NSError| {
                // SAFETY: WebKit memberi NSImage atau NSError yang valid selama handler berjalan
                let result = match unsafe { image.as_ref() } {
                    Some(image) => png_of(image),
                    None => Err(unsafe { error.as_ref() }
                        .map(|e| format!("Potret webview gagal: {}", e.localizedDescription()))
                        .unwrap_or_else(|| "Potret webview gagal".into())),
                };
                reply(&done, result);
            });
            unsafe { view.takeSnapshotWithConfiguration_completionHandler(Some(&config), &handler) };
        })
        .map_err(|e| format!("Webview tidak tersedia: {e}"))?;
    match tokio::time::timeout(Duration::from_secs(10), rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err("Potret webview dibatalkan".into()),
        Err(_) => {
            reply(&slot, Err(String::new()));
            Err("Potret webview habis waktu".into())
        }
    }
}

/// Salin PNG ke clipboard macOS (`NSPasteboard` umum, tipe `public.png`) di thread utama.
pub async fn copy_png<R: Runtime>(app: &tauri::AppHandle<R>, png: Vec<u8>) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    app.run_on_main_thread(move || {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        let data = NSData::with_bytes(&png);
        // SAFETY: NSPasteboardTypePNG adalah konstanta AppKit yang selalu ada
        let ok = unsafe { board.setData_forType(Some(&data), NSPasteboardTypePNG) };
        let _ = tx.send(if ok { Ok(()) } else { Err("Gambar tidak dapat disalin ke clipboard".into()) });
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "Clipboard tidak tersedia".to_string())?
}

#[cfg(test)]
mod tests {
    use super::{SnapRect, rect_valid};

    #[test]
    fn area_skrinsut_divalidasi() {
        let r = |x, y, w, h| rect_valid(&SnapRect { x, y, width: w, height: h });
        assert!(r(0.0, 48.0, 1200.0, 700.0));
        assert!(!r(0.0, 0.0, 0.0, 10.0));
        assert!(!r(0.0, 0.0, f64::NAN, 10.0));
        assert!(!r(0.0, 0.0, 20000.0, 10.0));
    }
}
