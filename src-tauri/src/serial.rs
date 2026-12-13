//! Port serial POSIX: Linux (`/dev/ttyUSB*`, `/dev/ttyACM*`, `/dev/ttyS*`, `/dev/ttyAMA*`, `/dev/rfcomm*`),
//! macOS (`/dev/cu.*`).
use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::ShellEvent;
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::State;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SerialOptions {
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    pub stop_bits: u8,
    pub parity: String,
    pub flow: String,
    #[serde(default)]
    pub echo: bool,
}

fn invalid(s: &str) -> ApiError {
    ApiError::new("serial", s)
}

/// macOS: hanya perangkat *callout* `/dev/cu.<nama>` (mis. `cu.usbserial-1410`, `cu.usbmodem14101`).
#[cfg(target_os = "macos")]
fn is_allowed_linux_serial_path(port: &str) -> bool {
    let Some(name) = port.strip_prefix("/dev/cu.") else {
        return false;
    };
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Port bawaan macOS yang bukan perangkat serial pengguna.
#[cfg(target_os = "macos")]
fn is_system_serial_port(path: &str) -> bool {
    matches!(
        path,
        "/dev/cu.Bluetooth-Incoming-Port" | "/dev/cu.debug-console" | "/dev/cu.wlan-debug"
    )
}

#[cfg(not(target_os = "macos"))]
fn is_allowed_linux_serial_path(port: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "/dev/ttyUSB",
        "/dev/ttyACM",
        "/dev/ttyS",
        "/dev/ttyAMA",
        "/dev/rfcomm",
    ];
    for pfx in PREFIXES {
        if let Some(num) = port.strip_prefix(pfx) {
            if !num.is_empty()
                && num.len() <= 4
                && num.bytes().all(|b| b.is_ascii_digit())
                && (num == "0" || !num.starts_with('0'))
            {
                return true;
            }
        }
    }
    false
}

pub fn validate(o: &SerialOptions) -> ApiResult<()> {
    if !is_allowed_linux_serial_path(&o.port)
        || !(50..=4_000_000).contains(&o.baud)
        || !(5..=8).contains(&o.data_bits)
        || !matches!(o.stop_bits, 1 | 2)
    {
        return Err(invalid(if cfg!(target_os = "macos") {
            "Konfigurasi serial tidak valid (gunakan mis. /dev/cu.usbserial-1410)"
        } else {
            "Konfigurasi serial tidak valid (gunakan mis. /dev/ttyUSB0 atau /dev/ttyACM0)"
        }));
    }
    if !matches!(o.parity.as_str(), "none" | "even" | "odd") {
        return Err(invalid(
            "Parity serial mendukung none, even, atau odd",
        ));
    }
    if !matches!(o.flow.as_str(), "none" | "hardware" | "software") {
        return Err(invalid("Flow control tidak valid"));
    }
    Ok(())
}

#[cfg(unix)]
pub struct SerialSession {
    input: mpsc::Sender<Vec<u8>>,
    cancel: CancellationToken,
    raw_fd: Option<std::os::fd::RawFd>,
    _keepalive: Arc<Mutex<Option<serialport::TTYPort>>>,
}

#[cfg(unix)]
impl SerialSession {
    pub fn open(o: SerialOptions) -> ApiResult<(Arc<Self>, mpsc::Receiver<ShellEvent>)> {
        use serialport::{DataBits, FlowControl, Parity, StopBits};
        use std::os::fd::AsRawFd;

        validate(&o)?;
        let data_bits = match o.data_bits {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            _ => DataBits::Eight,
        };
        let stop_bits = match o.stop_bits {
            2 => StopBits::Two,
            _ => StopBits::One,
        };
        let parity = match o.parity.as_str() {
            "even" => Parity::Even,
            "odd" => Parity::Odd,
            _ => Parity::None,
        };
        let flow = match o.flow.as_str() {
            "hardware" => FlowControl::Hardware,
            "software" => FlowControl::Software,
            _ => FlowControl::None,
        };

        let mut port = serialport::new(&o.port, o.baud)
            .data_bits(data_bits)
            .stop_bits(stop_bits)
            .parity(parity)
            .flow_control(flow)
            .timeout(Duration::from_millis(100))
            .open_native()
            .map_err(|e| {
                if e.kind == serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied)
                    && cfg!(target_os = "macos")
                {
                    invalid("Akses ditolak ke port serial. Tutup aplikasi lain yang sedang memakai port ini.")
                } else if e.kind == serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) {
                    invalid("Akses ditolak ke port serial. Tambahkan akun ke grup dialout: sudo usermod -aG dialout $USER (lalu login ulang).")
                } else {
                    invalid(&format!("Gagal membuka {}: {e}", o.port))
                }
            })?;

        let _ = port.set_exclusive(true);
        let fd = port.as_raw_fd();
        let writer_port = port
            .try_clone_native()
            .map_err(|e| invalid(&format!("Gagal menduplikasi port serial: {e}")))?;
        let reader_port = port
            .try_clone_native()
            .map_err(|e| invalid(&format!("Gagal menduplikasi pembaca serial: {e}")))?;

        let keepalive = Arc::new(Mutex::new(Some(port)));
        let (input, mut rx) = mpsc::channel::<Vec<u8>>(64);
        let (out, events) = mpsc::channel(16);
        let cancel = CancellationToken::new();

        let echo_stop = cancel.clone();
        let echo_out = out.clone();
        let echo = o.echo;
        let mut writer = writer_port;
        std::thread::Builder::new()
            .name("goshell-serial-write".into())
            .spawn(move || {
                while let Some(data) = rx.blocking_recv() {
                    if echo_stop.is_cancelled() {
                        break;
                    }
                    if writer.write_all(&data).is_err() {
                        echo_stop.cancel();
                        break;
                    }
                    if echo && echo_out.blocking_send(ShellEvent::Data(data)).is_err() {
                        break;
                    }
                }
            })?;

        let stop = cancel.clone();
        let mut reader = reader_port;
        std::thread::Builder::new()
            .name("goshell-serial-read".into())
            .spawn(move || {
                let mut buf = vec![0u8; 4096];
                let mut error = None;
                while !stop.is_cancelled() {
                    match reader.read(&mut buf) {
                        Ok(0) => {}
                        Ok(n) => {
                            if out
                                .blocking_send(ShellEvent::Data(buf[..n].to_vec()))
                                .is_err()
                            {
                                break;
                            }
                        }
                        Err(e)
                            if e.kind() == std::io::ErrorKind::TimedOut
                                || e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(e) => {
                            error = Some(e.to_string());
                            break;
                        }
                    }
                }
                stop.cancel();
                let _ = out.try_send(ShellEvent::Closed {
                    exit_code: None,
                    error,
                });
            })?;

        Ok((
            Arc::new(Self {
                input,
                cancel,
                raw_fd: Some(fd),
                _keepalive: keepalive,
            }),
            events,
        ))
    }

    pub async fn write_wait(&self, data: Vec<u8>) -> ApiResult<()> {
        tokio::select! {
            _ = self.cancel.cancelled() => Err(invalid("Port serial sudah ditutup")),
            r = self.input.send(data) => r.map_err(|_| invalid("Port serial sudah ditutup")),
        }
    }

    pub fn close(&self) {
        self.cancel.cancel();
        let _ = self._keepalive.lock().unwrap().take();
    }

    pub async fn send_break(&self) -> ApiResult<()> {
        if self.cancel.is_cancelled() {
            return Err(invalid("Port serial ditutup"));
        }
        let Some(fd) = self.raw_fd else {
            return Err(invalid("Handle port serial tidak tersedia"));
        };
        tokio::task::spawn_blocking(move || {
            let rc = unsafe { libc::tcsendbreak(fd, 0) };
            if rc != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            Ok(())
        })
        .await
        .map_err(|_| invalid("Pengiriman break gagal"))?
    }
}

#[cfg(unix)]
impl Drop for SerialSession {
    fn drop(&mut self) {
        self.close();
    }
}

#[tauri::command]
pub fn serial_ports(state: State<'_, Runtime>) -> ApiResult<Vec<String>> {
    state.work()?;
    let mut ports = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/dev") {
        for e in entries.flatten() {
            let path = e.path().to_string_lossy().into_owned();
            #[cfg(target_os = "macos")]
            if is_allowed_linux_serial_path(&path) && !is_system_serial_port(&path) {
                ports.push(path);
                continue;
            }
            #[cfg(not(target_os = "macos"))]
            if is_allowed_linux_serial_path(&path) {
                // Untuk /dev/ttyS*, hanya tampilkan yang benar-benar punya driver perangkat fisik
                if let Some(name) = path.strip_prefix("/dev/") {
                    if name.starts_with("ttyS")
                        && !std::path::Path::new(&format!("/sys/class/tty/{name}/device/driver"))
                            .exists()
                    {
                        continue;
                    }
                }
                ports.push(path);
            }
        }
    }
    ports.sort();
    Ok(ports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_serial_only_accepts_callout_devices() {
        let mut o = SerialOptions {
            port: "/dev/cu.usbserial-1410".into(),
            baud: 115200,
            data_bits: 8,
            stop_bits: 1,
            parity: "none".into(),
            flow: "none".into(),
            echo: false,
        };
        assert!(validate(&o).is_ok());
        o.port = "/dev/cu.usbmodem14101".into();
        assert!(validate(&o).is_ok());
        for bad in [
            "/dev/cu.",
            "/dev/cu../disk0",
            "/dev/cu.a/b",
            "/dev/tty.usbserial-1410",
            "/dev/disk0",
            "/dev/ttyUSB0",
            "",
        ] {
            o.port = bad.into();
            assert!(validate(&o).is_err(), "{bad}");
        }
        assert!(is_system_serial_port("/dev/cu.Bluetooth-Incoming-Port"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn serial_configuration_cannot_open_other_devices() {
        let mut o = SerialOptions {
            port: "/dev/ttyUSB0".into(),
            baud: 115200,
            data_bits: 8,
            stop_bits: 1,
            parity: "none".into(),
            flow: "none".into(),
            echo: false,
        };
        assert!(validate(&o).is_ok());
        o.port = "/dev/ttyACM1".into();
        assert!(validate(&o).is_ok());
        for bad in [
            "COM1",
            "/dev/sda",
            "/dev/ttyUSB01",
            "/dev/ttyUSB../sda",
            "/etc/passwd",
            "/dev/null",
            "",
        ] {
            o.port = bad.into();
            assert!(validate(&o).is_err(), "{bad}");
        }
    }
}
