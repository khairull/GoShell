//! Penyimpanan rahasia OS dan verifikasi kehadiran pengguna, dipakai `cloud.rs` (kunci kredensial lokal) dan
//! `hello.rs` (buka cepat).
//!
//! - Linux: Secret Service D-Bus (`secret-tool` → GNOME Keyring / KWallet) + Polkit (`pkcheck`).
//! - macOS: Keychain (item generik layanan `id.my.elkhair.goshell`) + LocalAuthentication (Touch ID / sandi akun Mac).
//!
//! Setiap rahasia dikenali dengan pasangan atribut (`purpose`/`hello_scope`, nilai). Di Linux pasangan itu menjadi
//! atribut Secret Service seperti sebelumnya, sehingga rahasia yang sudah tersimpan tetap terbaca.
use zeroize::Zeroizing;

#[cfg(any(target_os = "macos", target_os = "linux"))]
const APP: &str = "id.my.elkhair.goshell";

/// Penyimpanan rahasia OS bisa dipakai di sesi ini.
pub fn secret_store_available() -> bool {
    imp::secret_store_available()
}

/// Baca rahasia; `None` bila tidak ada atau penyimpanan tidak tersedia.
pub fn lookup(attr: &str, value: &str) -> Option<Zeroizing<String>> {
    imp::lookup(attr, value)
}

/// Simpan (atau timpa) rahasia. `false` bila penyimpanan menolak atau tidak tersedia.
pub fn store(label: &str, attr: &str, value: &str, secret: &str) -> bool {
    imp::store(label, attr, value, secret)
}

/// Hapus rahasia; diam bila tidak ada.
pub fn clear(attr: &str, value: &str) {
    imp::clear(attr, value)
}

/// Verifikasi kehadiran pengguna (Polkit / Touch ID) bisa dipakai di sesi ini.
pub fn presence_available() -> bool {
    imp::presence_available()
}

/// Minta pengguna membuktikan kehadirannya. `reason` tampil di dialog macOS.
pub fn verify_presence(reason: &str) -> Result<(), String> {
    imp::verify_presence(reason)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::APP;
    use zeroize::Zeroizing;

    fn session_bus() -> bool {
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
    }

    fn ok(bin: &str) -> bool {
        std::process::Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    pub fn secret_store_available() -> bool {
        session_bus() && ok("secret-tool")
    }

    pub fn lookup(attr: &str, value: &str) -> Option<Zeroizing<String>> {
        if !session_bus() {
            return None;
        }
        let out = std::process::Command::new("secret-tool")
            .args(["lookup", "application", APP, attr, value])
            .output()
            .ok()?;
        let stdout = Zeroizing::new(out.stdout);
        if !out.status.success() {
            return None;
        }
        Some(Zeroizing::new(
            String::from_utf8_lossy(&stdout).trim().to_string(),
        ))
    }

    pub fn store(label: &str, attr: &str, value: &str, secret: &str) -> bool {
        if !session_bus() {
            return false;
        }
        let Ok(mut child) = std::process::Command::new("secret-tool")
            .args([
                "store",
                &format!("--label={label}"),
                "application",
                APP,
                attr,
                value,
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            if stdin.write_all(secret.as_bytes()).is_err() {
                let _ = child.wait();
                return false;
            }
        }
        child.wait().is_ok_and(|s| s.success())
    }

    pub fn clear(attr: &str, value: &str) {
        if session_bus() {
            let _ = std::process::Command::new("secret-tool")
                .args(["clear", "application", APP, attr, value])
                .status();
        }
    }

    pub fn presence_available() -> bool {
        if !session_bus() {
            return false;
        }
        // Di WSL2 tanpa sesi desktop penuh (polkit agent), kembalikan false agar UI tidak membingungkan
        if std::path::Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists() {
            return false;
        }
        ok("pkcheck") && ok("secret-tool")
    }

    pub fn verify_presence(_reason: &str) -> Result<(), String> {
        let pid = std::process::id().to_string();
        let status = std::process::Command::new("pkcheck")
            .args([
                "--action-id",
                "org.freedesktop.policykit.exec",
                "--process",
                &pid,
                "--allow-user-interaction",
            ])
            .status()
            .map_err(|_| "Polkit tidak tersedia pada sistem ini".to_string())?;
        if !status.success() {
            return Err("Verifikasi pengguna Polkit/sidik jari dibatalkan atau ditolak".into());
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::APP;
    use zeroize::Zeroizing;

    /// Akun item Keychain = `atribut:nilai`, layanan = id aplikasi.
    fn account(attr: &str, value: &str) -> String {
        format!("{attr}:{value}")
    }

    pub fn secret_store_available() -> bool {
        true
    }

    pub fn lookup(attr: &str, value: &str) -> Option<Zeroizing<String>> {
        let bytes = Zeroizing::new(
            security_framework::passwords::get_generic_password(APP, &account(attr, value)).ok()?,
        );
        let text = std::str::from_utf8(&bytes).ok()?;
        Some(Zeroizing::new(text.trim().to_string()))
    }

    pub fn store(_label: &str, attr: &str, value: &str, secret: &str) -> bool {
        security_framework::passwords::set_generic_password(
            APP,
            &account(attr, value),
            secret.as_bytes(),
        )
        .is_ok()
    }

    pub fn clear(attr: &str, value: &str) {
        let _ = security_framework::passwords::delete_generic_password(APP, &account(attr, value));
    }

    pub fn presence_available() -> bool {
        use objc2_local_authentication::{LAContext, LAPolicy};
        unsafe {
            let ctx = LAContext::new();
            ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication)
                .is_ok()
        }
    }

    /// Touch ID bila ada, selain itu sandi akun Mac (`DeviceOwnerAuthentication`). Dipanggil dari `spawn_blocking`:
    /// balasan LocalAuthentication datang di antrean internal, jadi utas ini cukup menunggu kanal.
    pub fn verify_presence(reason: &str) -> Result<(), String> {
        use block2::RcBlock;
        use objc2::runtime::Bool;
        use objc2_foundation::{NSError, NSString};
        use objc2_local_authentication::{LAContext, LAPolicy};

        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        let reply = RcBlock::new(move |ok: Bool, _err: *mut NSError| {
            let _ = tx.send(ok.as_bool());
        });
        let reason = NSString::from_str(if reason.trim().is_empty() {
            "membuka vault GoShell"
        } else {
            reason
        });
        // Konteks harus tetap hidup selama evaluasi berjalan; dilepas sesudah balasan diterima.
        let ctx = unsafe { LAContext::new() };
        unsafe {
            ctx.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication,
                &reason,
                &reply,
            );
        }
        let result = rx.recv_timeout(std::time::Duration::from_secs(180));
        drop(ctx);
        match result {
            Ok(true) => Ok(()),
            Ok(false) => Err("Verifikasi Touch ID / sandi Mac dibatalkan atau ditolak".into()),
            Err(_) => Err("Verifikasi Touch ID / sandi Mac habis waktu".into()),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod imp {
    use zeroize::Zeroizing;
    pub fn secret_store_available() -> bool {
        false
    }
    pub fn lookup(_: &str, _: &str) -> Option<Zeroizing<String>> {
        None
    }
    pub fn store(_: &str, _: &str, _: &str, _: &str) -> bool {
        false
    }
    pub fn clear(_: &str, _: &str) {}
    pub fn presence_available() -> bool {
        false
    }
    pub fn verify_presence(_: &str) -> Result<(), String> {
        Err("Verifikasi perangkat tidak tersedia".into())
    }
}
