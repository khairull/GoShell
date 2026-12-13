//! Kamus CLI & Shortcut Interaktif GoShell (port Rust murni untuk Linux).
use crate::{
    config,
    state::{ApiError, ApiResult, Runtime},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use tauri::State;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliCategory {
    pub id: &'static str,
    pub label: &'static str,
    pub tint: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliEntry {
    pub id: String,
    pub category: String,
    pub code: String,
    pub title: String,
    pub description: String,
    pub is_shortcut: bool,
    #[serde(default)]
    pub keystroke_sequence: Option<String>,
    #[serde(default)]
    pub is_caution: bool,
    #[serde(default)]
    pub is_custom: bool,
}

pub const CATEGORIES: &[CliCategory] = &[
    CliCategory { id: "all", label: "Semua", tint: "#3FD0B4" },
    CliCategory { id: "fav", label: "★ Favorit", tint: "#F59E0B" },
    CliCategory { id: "Nano", label: "Nano Editor", tint: "#10B981" },
    CliCategory { id: "Vim", label: "Vim Editor", tint: "#22C55E" },
    CliCategory { id: "Bash", label: "Shortcut Terminal", tint: "#06B6D4" },
    CliCategory { id: "Ubuntu", label: "Ubuntu & Root", tint: "#F97316" },
    CliCategory { id: "Paket", label: "Paket & Update", tint: "#3B82F6" },
    CliCategory { id: "Service", label: "Service & Log", tint: "#8B5CF6" },
    CliCategory { id: "Jaringan", label: "Jaringan & Port", tint: "#0EA5E9" },
    CliCategory { id: "Disk", label: "Disk & Memori", tint: "#EC4899" },
    CliCategory { id: "Docker", label: "Docker", tint: "#6366F1" },
    CliCategory { id: "Database", label: "DB & Git CLI", tint: "#14B8A6" },
    CliCategory { id: "Keamanan", label: "Keamanan & CSIRT", tint: "#EF4444" },
    CliCategory { id: "Kustom", label: "Kustom", tint: "#A855F7" },
];

fn s_entry(
    id: &str,
    cat: &str,
    code: &str,
    title: &str,
    desc: &str,
    seq: &str,
    caution: bool,
) -> CliEntry {
    CliEntry {
        id: id.into(),
        category: cat.into(),
        code: code.into(),
        title: title.into(),
        description: desc.into(),
        is_shortcut: true,
        keystroke_sequence: Some(seq.into()),
        is_caution: caution,
        is_custom: false,
    }
}

fn c_entry(id: &str, cat: &str, code: &str, title: &str, desc: &str, caution: bool) -> CliEntry {
    CliEntry {
        id: id.into(),
        category: cat.into(),
        code: code.into(),
        title: title.into(),
        description: desc.into(),
        is_shortcut: false,
        keystroke_sequence: None,
        is_caution: caution,
        is_custom: false,
    }
}

pub fn builtin_entries() -> Vec<CliEntry> {
    let mut v = vec![
        // ---- NANO EDITOR ----
        s_entry("nano-save", "Nano", "Ctrl+O", "Simpan file (Write Out)", "Menyimpan perubahan ke disk tanpa keluar dari Nano (tekan Enter untuk konfirmasi nama).", "\x0f", false),
        s_entry("nano-exit", "Nano", "Ctrl+X", "Keluar dari Nano", "Menutup Nano (akan bertanya Y/N bila ada perubahan yang belum disimpan).", "\x18", false),
        s_entry("nano-cut", "Nano", "Ctrl+K", "Cut / potong 1 baris", "Memotong seluruh baris tempat kursor berada ke buffer.", "\x0b", false),
        s_entry("nano-paste", "Nano", "Ctrl+U", "Paste / uncut baris", "Menempelkan kembali baris/teks yang tadi dipotong (Ctrl+K) atau disalin (Alt+6).", "\x15", false),
        s_entry("nano-copy", "Nano", "Alt+6", "Copy 1 baris", "Menyalin baris saat ini tanpa menghapusnya, lalu tempel dengan Ctrl+U.", "\x1b6", false),
        s_entry("nano-mark", "Nano", "Alt+A", "Mulai seleksi / blok teks", "Aktifkan penanda blok, geser panah untuk memilih banyak baris, lalu Ctrl+K atau Alt+6.", "\x1ba", false),
        s_entry("nano-search", "Nano", "Ctrl+W", "Cari teks (Where Is)", "Mencari kata atau kalimat di dalam file.", "\x17", false),
        s_entry("nano-next", "Nano", "Alt+W", "Cari kecocokan berikutnya", "Melompat ke hasil pencarian berikutnya tanpa mengetik ulang kata kunci.", "\x1bw", false),
        s_entry("nano-replace", "Nano", "Ctrl+\\", "Cari & Ganti (Replace)", "Mencari teks lalu menggantinya satu per satu atau sekaligus (tekan A untuk All).", "\x1c", false),
        s_entry("nano-goto", "Nano", "Ctrl+_", "Lompat ke baris & kolom", "Masukkan nomor baris untuk langsung melompat ke baris tersebut.", "\x1f", false),
        s_entry("nano-undo", "Nano", "Alt+U", "Undo (batalkan edit)", "Membatalkan perubahan terakhir di Nano.", "\x1bu", false),
        s_entry("nano-redo", "Nano", "Alt+E", "Redo (ulangi edit)", "Mengembalikan perubahan yang baru saja di-undo.", "\x1be", false),
        s_entry("nano-linenum", "Nano", "Alt+N", "Tampilkan nomor baris", "Menyalakan atau mematikan tampilan nomor baris di sisi kiri Nano.", "\x1bn", false),
        s_entry("nano-home", "Nano", "Ctrl+A / Ctrl+E", "Ke awal / akhir baris", "Ctrl+A memindahkan kursor ke awal baris, Ctrl+E ke ujung kanan baris.", "\x01", false),
        s_entry("nano-help", "Nano", "Ctrl+G", "Buka panduan bantuan Nano", "Menampilkan daftar lengkap seluruh pintasan Nano.", "\x07", false),

        // ---- VIM EDITOR ----
        s_entry("vim-insert", "Vim", "i / a / o", "Masuk mode Insert (ketik)", "i = sebelum kursor, a = sesudah kursor, o = buat baris baru di bawah & langsung ketik.", "i", false),
        s_entry("vim-normal", "Vim", "Esc", "Kembali ke Normal Mode", "Keluar dari mode ketik/visual agar bisa menjalankan perintah titik-dua (:w, dd, dll.).", "\x1b", false),
        s_entry("vim-save", "Vim", ":w", "Simpan file", "Menyimpan perubahan ke file tanpa keluar dari Vim.", "\x1b:w\r", false),
        s_entry("vim-wq", "Vim", ":wq  atau  ZZ", "Simpan & keluar", "Menyimpan perubahan lalu menutup Vim.", "\x1b:wq\r", false),
        s_entry("vim-qbang", "Vim", ":q!", "Keluar paksa tanpa simpan", "Membuang seluruh perubahan yang belum disimpan dan langsung keluar.", "\x1b:q!\r", true),
        s_entry("vim-sudow", "Vim", ":w !sudo tee %", "Simpan saat lupa buka pakai sudo", "Trik penyelamat ketika terlanjur mengedit file /etc tanpa sudo dan ditolak readonly.", "\x1b:w !sudo tee %\r", false),
        s_entry("vim-dd", "Vim", "dd", "Cut / hapus 1 baris", "Menghapus 1 baris penuh (dan menyimpannya di register, bisa ditempel dengan p).", "\x1bdd", false),
        s_entry("vim-yy", "Vim", "yy", "Copy (yank) 1 baris", "Menyalin 1 baris penuh, lalu tekan p untuk paste.", "\x1byy", false),
        s_entry("vim-paste", "Vim", "p / P", "Paste sesudah / sebelum kursor", "p menempel di bawah baris saat ini; P menempel di atas baris saat ini.", "\x1bp", false),
        s_entry("vim-undo", "Vim", "u  dan  Ctrl+R", "Undo & Redo", "Tekan u di Normal mode untuk Undo; tekan Ctrl+R untuk Redo.", "\x1bu", false),
        s_entry("vim-search", "Vim", "/kata   (n / N)", "Cari teks maju & navigasi", "Ketik /kata lalu Enter; tekan n untuk hasil berikutnya, Shift+N untuk sebelumnya.", "\x1b/", false),
        s_entry("vim-replace", "Vim", ":%s/lama/baru/gc", "Find & Replace seluruh file", "Mengganti 'lama' menjadi 'baru' di seluruh baris dengan konfirmasi.", "\x1b:%s/", false),
        s_entry("vim-topbot", "Vim", "gg  /  G", "Lompat ke baris pertama / terakhir", "gg ke baris paling atas, Shift+G ke baris paling bawah, atau :100 ke baris 100.", "\x1bgg", false),
        s_entry("vim-num", "Vim", ":set number", "Tampilkan nomor baris", "Menampilkan nomor baris (:set nonumber untuk menyembunyikan).", "\x1b:set number\r", false),
        s_entry("vim-paste-mode", "Vim", ":set paste", "Mode tempel rapi (tanpa auto-indent rusak)", "Aktifkan sebelum paste kode panjang dari clipboard agar indentasi tidak berantakan.", "\x1b:set paste\r", false),
        s_entry("vim-visual", "Vim", "v / V / Ctrl+V", "Seleksi karakter / baris / kolom vertikal", "Ctrl+V sangat berguna untuk mengedit banyak baris sekaligus secara vertikal.", "\x16", false),

        // ---- SHORTCUT TERMINAL / BASH ----
        s_entry("bash-ctrlc", "Bash", "Ctrl+C", "Batalkan perintah / proses (SIGINT)", "Menghentikan proses yang sedang berjalan atau membatalkan baris yang sedang diketik.", "\x03", false),
        s_entry("bash-ctrll", "Bash", "Ctrl+L", "Bersihkan layar terminal", "Sama seperti mengetik clear, tetapi teks yang sedang diketik di prompt tetap utuh.", "\x0c", false),
        s_entry("bash-ctrlr", "Bash", "Ctrl+R", "Cari riwayat perintah mundur", "Ketik potongan perintah lama (mis. docker atau psql), tekan Ctrl+R lagi untuk mundur.", "\x12", false),
        s_entry("bash-ctrla", "Bash", "Ctrl+A  /  Ctrl+E", "Kursor ke awal / akhir baris perintah", "Berguna saat lupa mengetik sudo di depan perintah panjang: tekan Ctrl+A lalu ketik sudo.", "\x01", false),
        s_entry("bash-ctrlu", "Bash", "Ctrl+U", "Potong dari kursor ke awal baris", "Menghapus cepat seluruh ketikan di sebelah kiri kursor (tempel balik pakai Ctrl+Y).", "\x15", false),
        s_entry("bash-ctrlk", "Bash", "Ctrl+K", "Potong dari kursor ke akhir baris", "Menghapus seluruh ketikan dari posisi kursor sampai ujung kanan.", "\x0b", false),
        s_entry("bash-ctrlw", "Bash", "Ctrl+W", "Hapus 1 kata di sebelah kiri", "Menghapus per kata/argumen ke belakang tanpa menghapus seluruh baris.", "\x17", false),
        s_entry("bash-altdot", "Bash", "Alt+.", "Sisipkan argumen terakhir perintah sebelumnya", "Contoh: habis mkdir /var/www/app, ketik cd lalu tekan Alt+. maka otomatis terisi /var/www/app!", "\x1b.", false),
        c_entry("bash-sudobang", "Bash", "sudo !!", "Jalankan ulang perintah terakhir dengan sudo", "Penyelamat cepat saat perintah sebelumnya gagal karena 'Permission denied'.", false),
        s_entry("bash-ctrlz", "Bash", "Ctrl+Z  (lalu fg / bg)", "Tidurkan proses sementara ke background", "Menjeda program aktif; ketik fg untuk kembali masuk, atau bg agar lanjut di latar.", "\x1a", false),
        s_entry("bash-ctrld", "Bash", "Ctrl+D", "Keluar sesi shell / logout (EOF)", "Keluar dari sesi root (sudo su -) atau menutup sesi SSH saat baris perintah kosong.", "\x04", false),

        // ---- UBUNTU / DEBIAN & HAK AKSES ----
        c_entry("ub-sudosu", "Ubuntu", "sudo su -", "Masuk ke root penuh (login shell)", "Berpindah menjadi user root lengkap dengan environment & home /root.", false),
        c_entry("ub-sudoi", "Ubuntu", "sudo -i", "Shell interaktif root (standar Ubuntu/Debian)", "Alternatif bersih dari sudo su - menggunakan konfigurasi shell root.", false),
        c_entry("ub-whoami", "Ubuntu", "whoami && id && hostname -I", "Cek identitas user, grup & IP server", "Menampilkan user aktif, daftar grup (sudo/docker), serta seluruh IP server.", false),
        c_entry("ub-adduser", "Ubuntu", "sudo adduser nama_user && sudo usermod -aG sudo nama_user", "Buat user baru & beri hak sudo", "Membuat akun pengguna baru di Debian/Ubuntu beserta home folder dan akses administrator.", false),
        c_entry("ub-chmod-ssh", "Ubuntu", "chmod 700 ~/.ssh && chmod 600 ~/.ssh/authorized_keys", "Perbaiki izin folder & file SSH", "Wajib jika login SSH key ditolak karena permission ~/.ssh terlalu terbuka.", false),
        c_entry("ub-chown", "Ubuntu", "sudo chown -R www-data:www-data /var/www/html", "Ubah pemilik folder rekursif", "Mengatur kepemilikan direktori aplikasi web ke user/grup web server.", false),
        c_entry("ub-ls", "Ubuntu", "ls -lah --color=auto", "Daftar isi folder lengkap + file tersembunyi", "Menampilkan izin, pemilik, ukuran terbaca manusia (KB/MB/GB), dan dotfile.", false),
        c_entry("ub-find", "Ubuntu", "find /etc /var -iname \"*nginx*\" 2>/dev/null", "Cari file/folder berdasarkan nama", "Mencari lokasi file konfigurasi tanpa terganggu pesan Permission denied.", false),
        c_entry("ub-grep", "Ubuntu", "grep -rnI \"kata_kunci\" /etc/nginx/", "Cari isi teks di dalam banyak file", "Menampilkan nama file & nomor baris yang memuat teks tersebut (-I melewati file biner).", false),
        c_entry("ub-tar-c", "Ubuntu", "tar -czvf backup-$(date +%F).tar.gz nama_folder/", "Kompres folder ke .tar.gz", "Membuat arsip terkompresi lengkap dengan tanggal hari ini.", false),
        c_entry("ub-tar-x", "Ubuntu", "tar -xzvf arsip.tar.gz", "Ekstrak file .tar.gz", "Membongkar arsip .tar.gz ke direktori saat ini (tambahkan -C /tujuan untuk folder lain).", false),
        c_entry("ub-rsync", "Ubuntu", "rsync -avzP /sumber/ user@10.10.1.5:/tujuan/", "Sinkronisasi / copy folder cepat via SSH", "Menyalin folder besar dengan kompresi, progress bar, dan bisa dilanjutkan bila terputus.", false),
        c_entry("ub-tz", "Ubuntu", "sudo timedatectl set-timezone Asia/Makassar && timedatectl", "Atur zona waktu server (WITA)", "Mengubah timezone server Linux (ganti Asia/Jakarta untuk WIB atau Asia/Jayapura untuk WIT).", false),

        // ---- PAKET & UPDATE (APT DEBIAN/UBUNTU) ----
        c_entry("pkg-update", "Paket", "sudo apt update && sudo apt upgrade -y", "Update daftar & perbarui semua paket Debian/Ubuntu", "Memperbarui seluruh paket sistem tanpa konfirmasi manual.", true),
        c_entry("pkg-list", "Paket", "apt list --upgradable", "Lihat daftar paket yang belum di-update", "Mengecek paket apa saja yang memiliki versi baru tanpa menginstalnya.", false),
        c_entry("pkg-install", "Paket", "sudo apt install -y curl git htop unzip net-tools", "Instal peralatan standar admin server", "Memasang utilitas dasar yang sering dibutuhkan di server Debian/Ubuntu baru.", false),
        c_entry("pkg-clean", "Paket", "sudo apt autoremove -y && sudo apt clean", "Bersihkan paket sisa & cache apt", "Menghemat ruang disk dengan menghapus dependensi tak terpakai dan cache .deb.", false),
        c_entry("pkg-reboot", "Paket", "ls -l /var/run/reboot-required && cat /var/run/reboot-required.pkgs", "Cek apakah server butuh reboot pasca update", "Menampilkan paket (mis. kernel/libc) yang meminta server di-restart.", false),
        c_entry("pkg-os", "Paket", "cat /etc/os-release && uname -r", "Cek versi distro Debian/Ubuntu & versi Kernel", "Informasi lengkap nama rilis OS dan kernel yang sedang aktif.", false),

        // ---- SERVICE, PROSES & LOG ----
        c_entry("svc-status", "Service", "sudo systemctl status nginx --no-pager -l", "Cek status service systemd", "Melihat apakah service aktif/mati beserta potongan log terakhirnya.", false),
        c_entry("svc-restart", "Service", "sudo systemctl restart nginx", "Restart service", "Memulai ulang layanan setelah perubahan konfigurasi.", true),
        c_entry("svc-reload", "Service", "sudo nginx -t && sudo systemctl reload nginx", "Tes config Nginx lalu reload tanpa downtime", "Memastikan sintaks Nginx bebas error sebelum memuat ulang konfigurasi.", false),
        c_entry("svc-failed", "Service", "systemctl --failed", "Lihat semua service yang gagal / crash", "Mendeteksi cepat layanan sistem yang sedang bermasalah.", false),
        c_entry("svc-logf", "Service", "sudo journalctl -u nginx -f -n 100", "Pantau log service secara live (follow)", "Menampilkan 100 baris terakhir lalu terus memantau log baru yang masuk (Ctrl+C berhenti).", false),
        c_entry("svc-logerr", "Service", "sudo journalctl -p err -b --no-pager", "Lihat semua log error sejak boot terakhir", "Sangat efektif untuk investigasi masalah server setelah restart.", false),
        c_entry("svc-vacuum", "Service", "sudo journalctl --vacuum-size=500M", "Pangkas log systemd yang membengkak", "Membatasi ukuran jurnal log sistem maksimal 500 MB.", false),
        c_entry("svc-topmem", "Service", "ps aux --sort=-%mem | head -n 15", "15 proses pemakan RAM terbesar", "Mengurutkan proses yang paling banyak memakai memori saat ini.", false),
        c_entry("svc-topcpu", "Service", "ps aux --sort=-%cpu | head -n 15", "15 proses pemakan CPU tertinggi", "Mengurutkan proses yang paling membebani prosesor saat ini.", false),

        // ---- JARINGAN, PORT & FIREWALL ----
        c_entry("net-ports", "Jaringan", "sudo ss -tulpn", "Daftar semua port terbuka & nama prosesnya", "Pengganti modern netstat -tulpn untuk mengecek port TCP/UDP yang sedang listening.", false),
        c_entry("net-lsof", "Jaringan", "sudo lsof -i :8080", "Cek aplikasi apa yang memakai port tertentu", "Menemukan PID proses yang sedang menduduki port (mis. 8080).", false),
        c_entry("net-ip", "Jaringan", "ip -br -c a && ip route", "Ringkasan alamat IP & tabel routing", "Menampilkan daftar interface, status UP/DOWN, IP, dan default gateway dengan rapi.", false),
        c_entry("net-ufw", "Jaringan", "sudo ufw status numbered", "Lihat aturan firewall UFW bernomor", "Memudahkan pengecekan atau penghapusan aturan firewall berdasarkan nomor urut.", false),
        c_entry("net-ufw-allow", "Jaringan", "sudo ufw allow 443/tcp comment 'HTTPS'", "Buka port di firewall UFW", "Mengizinkan trafik masuk pada port tertentu disertai catatan komentar.", false),
        c_entry("net-curl", "Jaringan", "curl -I -L -k https://localhost", "Cek response header HTTP/HTTPS & redirect", "Menguji apakah web server merespons 200/301/502 secara lokal.", false),
        c_entry("net-nc", "Jaringan", "nc -zv 10.10.1.20 5432", "Tes koneksi port ke server lain (tanpa telnet)", "Memastikan apakah port database/service di server lain bisa dijangkau.", false),
        c_entry("net-dns", "Jaringan", "resolvectl status || cat /etc/resolv.conf", "Cek konfigurasi DNS server aktif", "Memeriksa nameserver yang sedang dipakai oleh server.", false),

        // ---- DISK, STORAGE & MEMORI ----
        c_entry("dsk-df", "Disk", "df -hT -x tmpfs -x devtmpfs", "Cek sisa kapasitas semua partisi disk", "Menampilkan ukuran total, terpakai, sisa, persentase, dan jenis filesystem.", false),
        c_entry("dsk-du", "Disk", "sudo du -xh --max-depth=1 / | sort -hr | head -n 15", "Cari folder pemakan disk terbesar di /", "Andalan utama saat disk server penuh 100% untuk melacak direktori penyebabnya.", false),
        c_entry("dsk-bigfiles", "Disk", "sudo find / -xdev -type f -size +200M -exec ls -lh {} + 2>/dev/null", "Cari semua file berukuran > 200 MB", "Menemukan file log, backup liar, atau core dump raksasa yang tersembunyi.", false),
        c_entry("dsk-truncate", "Disk", "sudo truncate -s 0 /var/log/syslog", "Kosongkan isi file log tanpa menghapus file", "Membebaskan ruang disk seketika tanpa merusak file descriptor aplikasi.", true),
        c_entry("dsk-free", "Disk", "free -h && swapon --show", "Cek pemakaian RAM, Cache & Swap", "Melihat memori tersedia (available) dan penggunaan swap.", false),
        c_entry("dsk-lsblk", "Disk", "lsblk -f", "Lihat struktur disk fisik, partisi & UUID", "Menampilkan pohon disk blok, titik mount, dan tipe partisi.", false),

        // ---- DOCKER & CONTAINER ----
        c_entry("dk-ps", "Docker", "docker ps -a --format \"table {{.Names}}\\t{{.Status}}\\t{{.Ports}}\"", "Daftar ringkas semua container & port", "Menampilkan nama container, status sehat/mati, dan pemetaan port secara rapi.", false),
        c_entry("dk-logs", "Docker", "docker logs -f --tail 100 nama_container", "Lihat log container secara live", "Menampilkan 100 baris terakhir dan mengikuti log baru container.", false),
        c_entry("dk-exec", "Docker", "docker exec -it nama_container sh", "Masuk ke shell di dalam container", "Ganti sh dengan bash bila image container berbasis Ubuntu/Debian.", false),
        c_entry("dk-stats", "Docker", "docker stats --no-stream", "Cek pemakaian CPU & RAM tiap container", "Snapshot penggunaan resource seluruh container yang berjalan.", false),
        c_entry("dk-comp", "Docker", "docker compose pull && docker compose up -d", "Update image & jalankan ulang Docker Compose", "Menarik image terbaru lalu memperbarui container yang berubah di background.", false),
        c_entry("dk-prune", "Docker", "docker image prune -f", "Bersihkan dangling image Docker tak terpakai", "Menghapus image yatim sisa build lama tanpa menyentuh container aktif.", false),

        // ---- DATABASE & GIT CLI ----
        c_entry("db-psql", "Database", "sudo -u postgres psql", "Masuk ke konsol PostgreSQL sebagai superuser", "Ketik \\l untuk daftar DB, \\c nama_db untuk pindah DB, \\dt untuk daftar tabel, \\q keluar.", false),
        c_entry("db-mysql", "Database", "sudo mysql -u root -p", "Masuk ke konsol MySQL / MariaDB", "Ketik SHOW DATABASES; USE nama_db; SHOW TABLES; EXIT;.", false),
        c_entry("db-pgdump", "Database", "sudo -u postgres pg_dump -Fc nama_db > backup-$(date +%F).dump", "Backup database PostgreSQL (custom terkompresi)", "Format terbaik untuk direstore cepat menggunakan pg_restore.", false),
        c_entry("db-mydump", "Database", "mysqldump -u root -p --single-transaction nama_db | gzip > backup-$(date +%F).sql.gz", "Backup MySQL/MariaDB tanpa mengunci tabel", "Aman dijalankan pada database InnoDB produksi dan langsung dikompresi gzip.", false),
        c_entry("git-st", "Database", "git status -sb && git log --oneline --graph -n 10", "Status branch & 10 commit terakhir", "Ringkasan cepat kondisi repositori Git di server.", false),

        // ---- KEAMANAN, AUDIT & CSIRT ----
        c_entry("sec-who", "Keamanan", "w && last -a -n 15", "Cek siapa yang sedang login & 15 riwayat login terakhir", "Melihat sesi SSH aktif saat ini beserta IP asal login sebelumnya.", false),
        c_entry("sec-brute", "Keamanan", "sudo grep \"Failed password\" /var/log/auth.log | awk '{print $(NF-3)}' | sort | uniq -c | sort -nr | head -n 15", "Top 15 IP penyerang brute-force SSH", "Merekap jumlah percobaan login gagal terbanyak per alamat IP di Ubuntu/Debian.", false),
        c_entry("sec-acc", "Keamanan", "sudo grep \"Accepted \" /var/log/auth.log | tail -n 25", "25 login SSH yang berhasil terakhir", "Memeriksa akun dan IP mana saja yang berhasil masuk ke server.", false),
        c_entry("sec-f2b", "Keamanan", "sudo fail2ban-client status sshd", "Cek daftar IP yang diblokir Fail2Ban", "Melihat jumlah serangan gagal dan daftar IP yang sedang di-ban.", false),
        c_entry("sec-ssl", "Keamanan", "echo | openssl s_client -connect localhost:443 2>/dev/null | openssl x509 -noout -subject -issuer -dates", "Cek penerbit & masa berlaku sertifikat SSL", "Memastikan kapan sertifikat TLS kedaluwarsa langsung dari CLI.", false),
        c_entry("sec-cron", "Keamanan", "crontab -l ; ls -la /etc/cron* /var/spool/cron/crontabs 2>/dev/null", "Audit seluruh jadwal Cron (cek backdoor/persistence)", "Langkah standar investigasi insiden CSIRT untuk memeriksa task terjadwal mencurigakan.", false),
        c_entry("sec-suid", "Keamanan", "sudo find / -perm -4000 -type f 2>/dev/null", "Audit file ber-izin SUID root", "Mendeteksi binary yang dapat dieksekusi dengan hak root.", false),
        c_entry("sec-sha", "Keamanan", "sha256sum nama_file", "Hitung hash SHA-256 file (verifikasi integritas / IOC)", "Mencocokkan keaslian paket atau sampel artefak insiden.", false),
    ];
    if cfg!(target_os = "macos") {
        v.extend(macos_entries());
    }
    v
}

/// Kategori kamus. Di macOS ditambah kategori "macOS & Homebrew" setelah "Ubuntu & Root".
pub fn categories() -> Vec<CliCategory> {
    let mut v = CATEGORIES.to_vec();
    if cfg!(target_os = "macos") {
        let at = v.iter().position(|c| c.id == "Ubuntu").map_or(v.len(), |i| i + 1);
        v.insert(at, MACOS_CATEGORY);
    }
    v
}

const MACOS_CATEGORY: CliCategory = CliCategory { id: "macOS", label: "macOS & Homebrew", tint: "#94A3B8" };

/// Perintah untuk shell lokal Mac (zsh). Hanya dimuat di build macOS.
fn macos_entries() -> Vec<CliEntry> {
    vec![
        c_entry("mac-sw", "macOS", "sw_vers && uname -m", "Versi macOS & arsitektur", "arm64 = Apple Silicon, x86_64 = Intel.", false),
        c_entry("mac-brew-update", "macOS", "brew update && brew upgrade", "Perbarui Homebrew & semua paket", "Menyegarkan daftar formula lalu memperbarui seluruh paket yang terpasang lewat Homebrew.", false),
        c_entry("mac-brew-install", "macOS", "brew install wget htop mtr nmap", "Pasang alat admin lewat Homebrew", "Homebrew adalah pengganti apt di Mac; pasang dulu dari brew.sh bila belum ada.", false),
        c_entry("mac-brew-info", "macOS", "brew search nama && brew info nama", "Cari paket & lihat detailnya", "Menampilkan versi, dependensi, dan catatan pemasangan paket Homebrew.", false),
        c_entry("mac-brew-services", "macOS", "brew services list", "Daftar layanan Homebrew", "Status layanan latar seperti postgresql, redis, atau nginx yang dipasang lewat Homebrew.", false),
        c_entry("mac-softupdate", "macOS", "softwareupdate -l", "Cek pembaruan macOS", "Menampilkan pembaruan sistem yang tersedia tanpa memasangnya.", false),
        c_entry("mac-ports", "macOS", "sudo lsof -nP -iTCP -sTCP:LISTEN", "Port TCP yang sedang listen", "Pengganti ss -tlnp di Mac: menampilkan proses dan port yang terbuka.", false),
        c_entry("mac-ip", "macOS", "ipconfig getifaddr en0 && netstat -rn -f inet | head -n 15", "IP lokal & tabel routing IPv4", "en0 biasanya Wi-Fi; gunakan networksetup -listallhardwareports untuk melihat nama antarmuka lain.", false),
        c_entry("mac-netports", "macOS", "networksetup -listallhardwareports", "Daftar antarmuka jaringan", "Memetakan nama perangkat (Wi-Fi, Ethernet, Thunderbolt) ke en0, en1, dan seterusnya.", false),
        c_entry("mac-dns", "macOS", "sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder", "Bersihkan cache DNS", "Berguna setelah mengubah DNS, /etc/hosts, atau tersambung ke VPN.", false),
        c_entry("mac-pbcopy", "macOS", "pbcopy < ~/.ssh/id_ed25519.pub", "Salin public key SSH ke clipboard", "pbcopy menyalin masukan ke clipboard Mac; pbpaste menempelkannya ke terminal.", false),
        c_entry("mac-sshadd", "macOS", "ssh-add --apple-use-keychain ~/.ssh/id_ed25519", "Simpan passphrase SSH key di Keychain", "Passphrase diingat Keychain macOS sehingga ssh-agent tidak menanyakannya lagi.", false),
        c_entry("mac-open", "macOS", "open .", "Buka folder saat ini di Finder", "open juga dapat membuka berkas dengan aplikasi bawaannya atau URL di browser.", false),
        c_entry("mac-caffeinate", "macOS", "caffeinate -dimsu", "Cegah Mac tidur selama proses berjalan", "Jalankan sebelum transfer atau tunnel panjang; hentikan dengan Ctrl+C.", false),
        c_entry("mac-disk", "macOS", "diskutil list && df -h /", "Daftar disk & ruang kosong", "Menampilkan partisi/volume APFS dan sisa ruang disk sistem.", false),
        c_entry("mac-mem", "macOS", "vm_stat && memory_pressure | tail -n 1", "Pemakaian memori & tekanan memori", "Baris terakhir memory_pressure menunjukkan persentase memori bebas sistem.", false),
        c_entry("mac-serial", "macOS", "ls /dev/cu.*", "Daftar port serial", "Adaptor USB-serial muncul sebagai /dev/cu.usbserial-* atau /dev/cu.usbmodem*.", false),
        c_entry("mac-mdfind", "macOS", "mdfind -name nama_file", "Cari berkas lewat indeks Spotlight", "Jauh lebih cepat daripada find untuk mencari di seluruh disk.", false),
        c_entry("mac-shasum", "macOS", "shasum -a 256 nama_file", "Hitung hash SHA-256 file", "Pengganti sha256sum di Mac untuk verifikasi unduhan atau artefak insiden.", false),
        c_entry("mac-log", "macOS", "log show --last 1h --info --predicate 'process == \"sshd\"'", "Log sistem 1 jam terakhir (contoh: sshd)", "macOS memakai unified log, bukan /var/log/auth.log; ganti nama proses sesuai kebutuhan.", false),
        c_entry("mac-launchd", "macOS", "launchctl list | grep -v com.apple", "Layanan launchd non-Apple", "Audit persistence CSIRT: proses latar yang bukan bawaan Apple.", false),
        c_entry("mac-persist", "macOS", "ls -la ~/Library/LaunchAgents /Library/LaunchAgents /Library/LaunchDaemons", "Audit LaunchAgents & LaunchDaemons", "Lokasi umum backdoor/persistence di macOS; periksa berkas .plist yang tidak dikenal.", false),
        c_entry("mac-codesign", "macOS", "codesign -dv --verbose=2 /Applications/NamaApp.app; spctl -a -vv /Applications/NamaApp.app", "Cek tanda tangan & status Gatekeeper aplikasi", "Menampilkan penanda tangan aplikasi dan apakah Gatekeeper mengizinkannya.", false),
        c_entry("mac-quarantine", "macOS", "xattr -dr com.apple.quarantine /Applications/GoShell.app", "Lepas tanda karantina aplikasi", "Untuk aplikasi tepercaya tanpa notarisasi (mis. GoShell) yang ditolak Gatekeeper saat pertama dibuka.", true),
    ]
}

fn named_key(k: &str) -> Option<&'static str> {
    match k.to_ascii_lowercase().as_str() {
        "esc" | "escape" => Some("\x1b"),
        "enter" | "return" | "ret" => Some("\r"),
        "tab" => Some("\t"),
        "space" | "spasi" => Some(" "),
        "backspace" | "bksp" => Some("\x7f"),
        "delete" | "del" => Some("\x1b[3~"),
        "insert" | "ins" => Some("\x1b[2~"),
        "up" | "↑" => Some("\x1b[A"),
        "down" | "↓" => Some("\x1b[B"),
        "right" | "→" => Some("\x1b[C"),
        "left" | "←" => Some("\x1b[D"),
        "home" => Some("\x1b[H"),
        "end" => Some("\x1b[F"),
        "pgup" | "pageup" => Some("\x1b[5~"),
        "pgdn" | "pagedown" => Some("\x1b[6~"),
        "f1" => Some("\x1bOP"),
        "f2" => Some("\x1bOQ"),
        "f3" => Some("\x1bOR"),
        "f4" => Some("\x1bOS"),
        "f5" => Some("\x1b[15~"),
        "f6" => Some("\x1b[17~"),
        "f7" => Some("\x1b[18~"),
        "f8" => Some("\x1b[19~"),
        "f9" => Some("\x1b[20~"),
        "f10" => Some("\x1b[21~"),
        "f11" => Some("\x1b[23~"),
        "f12" => Some("\x1b[24~"),
        _ => None,
    }
}

fn cursor_final(k: &str) -> Option<char> {
    match k.to_ascii_lowercase().as_str() {
        "up" => Some('A'),
        "down" => Some('B'),
        "right" => Some('C'),
        "left" => Some('D'),
        "home" => Some('H'),
        "end" => Some('F'),
        _ => None,
    }
}

pub fn parse_key_sequence(text: &str) -> Result<String, String> {
    let parts: Vec<&str> = text
        .split([' ', ','])
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("Shortcut masih kosong".into());
    }
    let mut out = String::new();
    for part in parts {
        out.push_str(&parse_one_key(part)?);
    }
    Ok(out)
}

fn parse_one_key(part: &str) -> Result<String, String> {
    let mut tokens: Vec<&str> = Vec::new();
    let mut rest = part;
    loop {
        let split_pos = rest
            .char_indices()
            .skip(1)
            .find(|&(_, ch)| ch == '+' || ch == '-')
            .map(|(idx, _)| idx);
        match split_pos {
            Some(i) if i < rest.len() - 1 => {
                tokens.push(&rest[..i]);
                rest = &rest[i + 1..];
            }
            _ => {
                tokens.push(rest);
                break;
            }
        }
    }

    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    for m in &tokens[..tokens.len() - 1] {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => ctrl = true,
            "alt" | "meta" | "option" | "opt" => alt = true,
            "shift" => shift = true,
            _ => return Ok(part.to_string()),
        }
    }
    let mut key = tokens.last().copied().unwrap_or("");
    if tokens.len() == 1 && key.len() == 2 && key.starts_with('^') {
        ctrl = true;
        key = &key[1..];
    }
    if !(ctrl || alt || shift) {
        return Ok(named_key(key)
            .map(str::to_string)
            .unwrap_or_else(|| key.to_string()));
    }
    if let Some(fin) = cursor_final(key) {
        let modif = 1 + u8::from(shift) + if alt { 2 } else { 0 } + if ctrl { 4 } else { 0 };
        return Ok(format!("\x1b[1;{modif}{fin}"));
    }
    if key.eq_ignore_ascii_case("tab") && shift && !ctrl {
        return Ok(format!("{}\x1b[Z", if alt { "\x1b" } else { "" }));
    }

    let core = if key.chars().count() > 1 {
        if let Some(named) = named_key(key) {
            if ctrl && key.eq_ignore_ascii_case("space") {
                "\0".to_string()
            } else if ctrl || shift {
                return Err(format!("Kombinasi {part} tidak didukung terminal"));
            } else {
                named.to_string()
            }
        } else {
            return Err(format!("Tombol \"{key}\" tidak dikenal"));
        }
    } else if let Some(c) = key.chars().next() {
        if ctrl {
            let u = c.to_ascii_uppercase();
            if u.is_ascii_uppercase() {
                ((u as u8 - b'A' + 1) as char).to_string()
            } else {
                match c {
                    '@' | '2' | ' ' => "\0".to_string(),
                    '[' | '3' => "\x1b".to_string(),
                    '\\' | '4' => "\x1c".to_string(),
                    ']' | '5' => "\x1d".to_string(),
                    '^' | '6' => "\x1e".to_string(),
                    '_' | '-' | '7' | '/' => "\x1f".to_string(),
                    '?' | '8' => "\x7f".to_string(),
                    _ => return Err(format!("Ctrl+{c} tidak punya kode terminal")),
                }
            }
        } else if shift {
            c.to_uppercase().to_string()
        } else {
            c.to_string()
        }
    } else {
        return Err("Shortcut kosong".into());
    };

    Ok(format!("{}{core}", if alt { "\x1b" } else { "" }))
}

#[tauri::command]
pub fn cli_dict_list(state: State<'_, Runtime>) -> ApiResult<Value> {
    state.work()?;
    let favs: HashSet<String> = config::load(&state.data_dir, "cli-dict-favs").unwrap_or_default();
    let mut custom: Vec<CliEntry> =
        config::load(&state.data_dir, "cli-dict-custom").unwrap_or_default();
    for entry in &mut custom {
        if entry.is_shortcut && entry.keystroke_sequence.as_deref().unwrap_or("").is_empty() {
            if let Ok(seq) = parse_key_sequence(&entry.code) {
                entry.keystroke_sequence = Some(seq);
            }
        }
    }
    let mut all = custom;
    all.extend(builtin_entries());
    Ok(json!({
        "categories": categories(),
        "favorites": favs,
        "entries": all,
    }))
}

#[tauri::command]
pub fn cli_dict_toggle_fav(state: State<'_, Runtime>, id: String) -> ApiResult<Vec<String>> {
    state.work()?;
    let mut favs: HashSet<String> =
        config::load(&state.data_dir, "cli-dict-favs").unwrap_or_default();
    if !favs.remove(&id) {
        favs.insert(id);
    }
    config::save(&state.data_dir, "cli-dict-favs", &favs)?;
    Ok(favs.into_iter().collect())
}

#[tauri::command]
pub fn cli_dict_add_custom(
    state: State<'_, Runtime>,
    mut entry: CliEntry,
) -> ApiResult<CliEntry> {
    state.work()?;
    if entry.code.trim().is_empty() || entry.title.trim().is_empty() {
        return Err(ApiError::new(
            "invalid",
            "Isi kode perintah/shortcut dan judul terlebih dahulu",
        ));
    }
    if entry.is_shortcut {
        let seq = parse_key_sequence(&entry.code).map_err(|e| ApiError::new("invalid", e))?;
        entry.keystroke_sequence = Some(seq);
    }
    entry.id = format!("cust:{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
    if entry.category.trim().is_empty() {
        entry.category = "Kustom".into();
    }
    entry.is_custom = true;
    let mut custom: Vec<CliEntry> =
        config::load(&state.data_dir, "cli-dict-custom").unwrap_or_default();
    if custom.len() >= 500 {
        return Err(ApiError::new("limit", "Batas 500 entri kustom tercapai"));
    }
    custom.insert(0, entry.clone());
    config::save(&state.data_dir, "cli-dict-custom", &custom)?;
    Ok(entry)
}

#[tauri::command]
pub fn cli_dict_remove_custom(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    state.work()?;
    let mut custom: Vec<CliEntry> =
        config::load(&state.data_dir, "cli-dict-custom").unwrap_or_default();
    custom.retain(|x| x.id != id);
    config::save(&state.data_dir, "cli-dict-custom", &custom)
}

#[tauri::command]
pub fn cli_dict_parse_keys(text: String) -> ApiResult<String> {
    parse_key_sequence(&text).map_err(|e| ApiError::new("invalid", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_sequence_parses_nano_vim_and_xterm_modifiers() {
        assert_eq!(parse_key_sequence("Ctrl+O").unwrap(), "\x0f");
        assert_eq!(parse_key_sequence("Esc :wq Enter").unwrap(), "\x1b:wq\r");
        assert_eq!(parse_key_sequence("Alt+6").unwrap(), "\x1b6");
        assert_eq!(parse_key_sequence("Ctrl+Shift+Up").unwrap(), "\x1b[1;6A");
        assert!(builtin_entries().len() >= 80);
    }

    #[test]
    fn builtin_ids_are_unique_and_macos_entries_have_category() {
        let mut all = builtin_entries();
        if !cfg!(target_os = "macos") {
            all.extend(macos_entries());
        }
        let mut seen = HashSet::new();
        for e in &all {
            assert!(seen.insert(e.id.clone()), "id ganda: {}", e.id);
        }
        let cats = categories();
        assert!(macos_entries().iter().all(|e| e.category == MACOS_CATEGORY.id));
        assert_eq!(cats.iter().any(|c| c.id == MACOS_CATEGORY.id), cfg!(target_os = "macos"));
        for e in &all {
            assert!(
                e.category == MACOS_CATEGORY.id || cats.iter().any(|c| c.id == e.category),
                "kategori tidak dikenal: {}",
                e.category
            );
        }
    }
}
