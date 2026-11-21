//! Buat vault uji berisi satu host yang menunjuk ke server uji (`uji_sshd`), untuk menguji
//! bahwa vault buatan desktop bisa dibuka di Android (format `GOSH` v2 yang sama).
//!
//!     cargo run --example buat_vault_uji -- <file-vault> <master-password> [host=10.0.2.2] [port=2222]
//!
//! Login server uji: uji / UjiPassword123. Jangan dipakai untuk data sungguhan.

use goshell_core::{Host, Vault};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (path, pw) = (a.get(1).expect("file vault").clone(), a.get(2).expect("master password").clone());
    let host = a.get(3).cloned().unwrap_or_else(|| "10.0.2.2".into());
    let port: u16 = a.get(4).and_then(|p| p.parse().ok()).unwrap_or(2222);

    let _ = std::fs::remove_file(&path);
    let v = Vault::create(path.clone(), pw).expect("buat vault");
    let h: Host = serde_json::from_value(serde_json::json!({
        "id": "", "hostname": host, "label": "Server uji (dari Windows)", "tags": ["uji"], "color": "#22C55E",
        "port": port, "username": "uji", "auth": "password", "password": "UjiPassword123",
        "updated_at": 0, "deleted": false
    }))
    .expect("host");
    v.upsert_host(h).expect("simpan host");
    println!("OK: {path} ({} host)", v.hosts().len());
}
