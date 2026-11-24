#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("Master password salah")]
    WrongPassword,
    #[error("Vault sudah ada")]
    AlreadyExists,
    #[error("Data tidak ditemukan")]
    NotFound,
    #[error("Master password minimal 10 karakter")]
    WeakPassword,
    #[error("Vault di Google Drive memakai master password lain")]
    KeyMismatch,
    #[error("SSH key tidak valid: {msg}")]
    InvalidKey { msg: String },
    #[error("File vault rusak: {msg}")]
    Corrupt { msg: String },
    #[error("Koneksi SSH gagal: {msg}")]
    Ssh { msg: String },
    #[error("Proxy: {msg}")]
    Proxy { msg: String },
    #[error("Login ditolak server — periksa username, password, atau key")]
    AuthFailed,
    #[error("Kunci server {host}:{port} berubah (sekarang {fingerprint})! Bisa jadi server diganti atau ada serangan man-in-the-middle. Verifikasi lewat jalur lain, lalu hapus entri lama di Known Hosts.")]
    HostKeyChanged { host: String, port: u16, fingerprint: String },
    /// Host belum ada di known_hosts. App menampilkan fingerprint, dan bila pengguna setuju
    /// memanggil `known_hosts_trust(host, port, pubkey)` lalu mengulang koneksi.
    /// Vault berisi dua kunci berbeda untuk host:port yang sama (dipercaya di perangkat berbeda).
    #[error("Kunci server {host}:{port} bertentangan antarperangkat ({fingerprints}). Koneksi ditolak — verifikasi lewat jalur lain, lalu hapus kunci yang salah di Known Hosts.")]
    HostKeyConflict { host: String, port: u16, fingerprints: String },
    /// Vault dibuat/diubah oleh versi GoShell yang lebih baru.
    #[error("Vault ini memakai format lebih baru (skema {found}, didukung {supported}). Perbarui GoShell agar data tidak hilang.")]
    VaultTooNew { found: u32, supported: u32 },
    #[error("Server {host}:{port} belum dikenal. Fingerprint {algorithm}: {fingerprint}")]
    UnknownHostKey { host: String, port: u16, algorithm: String, fingerprint: String, pubkey: String },
    #[error("Server meminta verifikasi tambahan yang tidak bisa dijawab otomatis: {prompt}")]
    InteractiveAuth { prompt: String },
    #[error("Data tidak valid: {msg}")]
    Invalid { msg: String },
    #[error("Nama file dari server ditolak ({reason}): {name:?}")]
    UnsafePath { name: String, reason: String },
    #[error("Database: {msg}")]
    Db { msg: String },
    /// Sync: login ke penyedia tidak berlaku lagi (401) — app meminta login ulang lalu membuang kredensial lama.
    #[error("Sesi sync {provider} berakhir. Masuk lagi untuk melanjutkan sync.")]
    CloudAuth { provider: String },
    /// Sync: server membatasi laju permintaan (HTTP 429 Too Many Requests).
    #[error("{provider} membatasi permintaan sementara (HTTP 429). Coba lagi dalam {retry_after_secs} detik.")]
    RateLimited { provider: String, retry_after_secs: u64 },
    #[error("Sync: {msg}")]
    Cloud { msg: String },
    /// Salinan di cloud berubah dari perangkat lain di tengah sync (sync diulang otomatis sekali).
    #[error("Salinan vault di cloud baru saja berubah dari perangkat lain — sync akan diulang")]
    SyncConflict,
    #[error("Transfer dibatalkan")]
    Cancelled,
    #[error("Gagal membaca/menulis file: {msg}")]
    Io { msg: String },
}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Io { msg: e.to_string() }
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Corrupt { msg: e.to_string() }
    }
}
