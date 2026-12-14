//! Potret isi webview GoShell sendiri (tanpa izin/portal tangkap layar sistem). Linux: WebKitGTK
//! `webkit_web_view_get_snapshot` (area terlihat) lalu dipotong sesuai `SnapRect`; macOS: `crate::macsnap`
//! (WKWebView `takeSnapshot`). Pemanggil sama di kedua OS: `snapshot_webview(window, rect)` → PNG.

use serde::Deserialize;

/// Area dalam piksel CSS (hasil `getBoundingClientRect`). `None` = seluruh webview.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct SnapRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Area piksel gambar (dibulatkan & dipotong ke batas gambar) untuk `rect` CSS pada skala `scale`
/// (piksel gambar per piksel CSS). `None` bila area kosong / di luar gambar.
// macOS memotong lewat WKSnapshotConfiguration.rect (crate::macsnap), jadi hanya Linux yang memakainya
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn pixel_rect(
    rect: &SnapRect,
    scale: f64,
    img_w: i32,
    img_h: i32,
) -> Option<(i32, i32, i32, i32)> {
    if ![rect.x, rect.y, rect.width, rect.height, scale]
        .iter()
        .all(|v| v.is_finite())
        || scale <= 0.0
    {
        return None;
    }
    let x0 = ((rect.x * scale).round() as i64).clamp(0, img_w as i64);
    let y0 = ((rect.y * scale).round() as i64).clamp(0, img_h as i64);
    let x1 = (((rect.x + rect.width) * scale).round() as i64).clamp(0, img_w as i64);
    let y1 = (((rect.y + rect.height) * scale).round() as i64).clamp(0, img_h as i64);
    (x1 > x0 && y1 > y0).then_some((x0 as i32, y0 as i32, (x1 - x0) as i32, (y1 - y0) as i32))
}

#[cfg(target_os = "linux")]
pub async fn snapshot_webview<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    rect: Option<SnapRect>,
) -> Result<Vec<u8>, String> {
    use gtk::prelude::WidgetExt;
    use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

    let (tx, rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>, String>>();
    window
        .with_webview(move |wv| {
            let view = wv.inner();
            let css_width = f64::from(view.allocated_width().max(1));
            view.snapshot(
                SnapshotRegion::Visible,
                SnapshotOptions::NONE,
                None::<&gio::Cancellable>,
                move |res| {
                    let out = (|| {
                        let surface =
                            res.map_err(|e| format!("Webview tidak bisa dipotret: {e}"))?;
                        let img = cairo::ImageSurface::try_from(surface)
                            .map_err(|_| "Hasil potret webview bukan gambar".to_string())?;
                        let (w, h) = (img.width(), img.height());
                        let (x, y, cw, ch) = match rect {
                            None => (0, 0, w, h),
                            Some(r) => pixel_rect(&r, f64::from(w) / css_width, w, h)
                                .ok_or("Area skrinsut kosong atau di luar jendela")?,
                        };
                        let pix = gdk::pixbuf_get_from_surface(&img, x, y, cw, ch)
                            .ok_or("Gambar skrinsut tidak bisa dibuat")?;
                        pix.save_to_bufferv("png", &[])
                            .map_err(|e| format!("PNG skrinsut gagal dibuat: {e}"))
                    })();
                    let _ = tx.send(out);
                },
            );
        })
        .map_err(|e| format!("Webview tidak tersedia: {e}"))?;
    tokio::time::timeout(std::time::Duration::from_secs(10), rx)
        .await
        .map_err(|_| "Potret webview melewati batas waktu".to_string())?
        .map_err(|_| "Potret webview dibatalkan".to_string())?
}

#[cfg(target_os = "macos")]
pub async fn snapshot_webview<R: tauri::Runtime>(
    window: &tauri::WebviewWindow<R>,
    rect: Option<SnapRect>,
) -> Result<Vec<u8>, String> {
    crate::macsnap::snapshot_png(window, rect).await
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub async fn snapshot_webview<R: tauri::Runtime>(
    _window: &tauri::WebviewWindow<R>,
    _rect: Option<SnapRect>,
) -> Result<Vec<u8>, String> {
    Err("Skrinsut belum didukung di sistem ini".into())
}

/// Salin PNG ke clipboard sistem sebagai gambar.
#[cfg(target_os = "linux")]
pub async fn copy_png<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    png: Vec<u8>,
) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<(), String>>();
    app.run_on_main_thread(move || {
        let out = (|| {
            let loader = gdk_pixbuf::PixbufLoader::with_type("png").map_err(|e| e.to_string())?;
            use gdk_pixbuf::prelude::PixbufLoaderExt;
            loader.write(&png).map_err(|e| e.to_string())?;
            loader.close().map_err(|e| e.to_string())?;
            let pix = loader.pixbuf().ok_or("Gambar tidak terbaca")?;
            gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_image(&pix);
            Ok(())
        })();
        let _ = tx.send(out);
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|_| "Clipboard tidak tersedia".to_string())?
}

#[cfg(target_os = "macos")]
pub async fn copy_png<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    png: Vec<u8>,
) -> Result<(), String> {
    crate::macsnap::copy_png(app, png).await
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub async fn copy_png<R: tauri::Runtime>(
    _app: &tauri::AppHandle<R>,
    _png: Vec<u8>,
) -> Result<(), String> {
    Err("Salin gambar ke clipboard belum didukung di sistem ini".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_piksel_diskala_dan_dipotong() {
        let r = SnapRect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        };
        assert_eq!(pixel_rect(&r, 1.0, 800, 600), Some((10, 20, 100, 50)));
        assert_eq!(pixel_rect(&r, 2.0, 800, 600), Some((20, 40, 200, 100)));
        // sebagian di luar gambar → dipotong
        let r2 = SnapRect {
            x: 750.0,
            y: -10.0,
            width: 100.0,
            height: 50.0,
        };
        assert_eq!(pixel_rect(&r2, 1.0, 800, 600), Some((750, 0, 50, 40)));
        // kosong / di luar / tidak valid
        assert_eq!(pixel_rect(&SnapRect { x: 900.0, ..r }, 1.0, 800, 600), None);
        assert_eq!(
            pixel_rect(&SnapRect { width: 0.0, ..r }, 1.0, 800, 600),
            None
        );
        assert_eq!(
            pixel_rect(&SnapRect { x: f64::NAN, ..r }, 1.0, 800, 600),
            None
        );
        assert_eq!(pixel_rect(&r, 0.0, 800, 600), None);
    }
}
