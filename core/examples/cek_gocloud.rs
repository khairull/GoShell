//! Diagnosis koneksi ke server GoCloud/Nextcloud: menjalankan langkah 1 Login Flow v2 (tanpa kredensial)
//! dan mencetak hasil atau rantai error lengkap.
//!
//!     cargo run --example cek_gocloud -- [server=gocloud.gorontaloprov.go.id]

#[tokio::main]
async fn main() {
    let server = std::env::args().nth(1).unwrap_or_else(|| "gocloud.gorontaloprov.go.id".into());
    match goshell_core::nextcloud_login_start(server.clone()).await {
        Ok(s) => println!("OK: {} → login {}", s.server, s.login_url.split("/login/").next().unwrap_or("")),
        Err(e) => println!("GAGAL: {e}"),
    }
}
