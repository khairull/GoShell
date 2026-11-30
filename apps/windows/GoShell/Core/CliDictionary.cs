using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text.Json;

namespace GoShell;

/// <summary>
/// Satu entri kamus CLI / shortcut interaktif.
/// - Jika <see cref="IsShortcut"/> == true, <see cref="KeystrokeSequence"/> adalah byte kontrol mentah yang bisa dikirim
///   langsung ke editor/shell aktif di terminal (mis. `\u0015` untuk Ctrl+U di Nano, atau `\u001b:wq\r` di Vim).
/// - Jika <see cref="IsShortcut"/> == false, <see cref="Command"/> dapat ditempel (tanpa Enter) atau langsung dijalankan.
/// </summary>
internal sealed class CliEntry
{
    public string Id { get; set; } = "";
    public string Category { get; set; } = "";
    public string Code { get; set; } = "";        // tampilan shortcut/perintah, mis. "Ctrl+U" atau "sudo su -"
    public string Title { get; set; } = "";       // judul singkat, mis. "Masuk ke root penuh"
    public string Description { get; set; } = ""; // penjelasan praktis
    public bool IsShortcut { get; set; }
    public string? KeystrokeSequence { get; set; }
    public bool IsCaution { get; set; }
    public bool IsCustom { get; set; }
}

internal static class CliDictionary
{
    public static readonly (string Id, string Label, string Tint)[] Categories =
    [
        ("all", "Semua", "#3FD0B4"),
        ("fav", "★ Favorit", "#F59E0B"),
        ("Nano", "Nano Editor", "#10B981"),
        ("Vim", "Vim Editor", "#22C55E"),
        ("Bash", "Shortcut Terminal", "#06B6D4"),
        ("Ubuntu", "Ubuntu & Root", "#F97316"),
        ("Paket", "Paket & Update", "#3B82F6"),
        ("Service", "Service & Log", "#8B5CF6"),
        ("Jaringan", "Jaringan & Port", "#0EA5E9"),
        ("Disk", "Disk & Memori", "#EC4899"),
        ("Docker", "Docker", "#6366F1"),
        ("Database", "DB & Git CLI", "#14B8A6"),
        ("Keamanan", "Keamanan & CSIRT", "#EF4444"),
        ("Kustom", "Kustom", "#A855F7"),
    ];

    private static HashSet<string>? _favs;
    private static List<CliEntry>? _custom;

    private static string FavPath => Path.Combine(Config.LocalDir, "cli-dict-favs.json");
    private static string CustomPath => Path.Combine(Config.DataDir, "cli-dict-custom.json");

    public static HashSet<string> Favorites
    {
        get
        {
            if (_favs != null) return _favs;
            try { if (File.Exists(FavPath)) _favs = JsonSerializer.Deserialize<HashSet<string>>(File.ReadAllText(FavPath)); } catch { }
            return _favs ??= [];
        }
    }

    public static bool IsFavorite(string id) => Favorites.Contains(id);

    public static void ToggleFavorite(string id)
    {
        if (!Favorites.Remove(id)) Favorites.Add(id);
        try { File.WriteAllText(FavPath, JsonSerializer.Serialize(Favorites)); } catch { }
    }

    public static List<CliEntry> CustomEntries
    {
        get
        {
            if (_custom != null) return _custom;
            try { if (File.Exists(CustomPath)) _custom = JsonSerializer.Deserialize<List<CliEntry>>(File.ReadAllText(CustomPath)); } catch { }
            _custom ??= [];
            // Shortcut kustom versi lama disimpan tanpa urutan tombol → lengkapi dari teks shortcut-nya
            foreach (var e in _custom.Where(x => x.IsShortcut && string.IsNullOrEmpty(x.KeystrokeSequence)))
                if (KeySequence.TryParse(e.Code, out var seq, out _)) e.KeystrokeSequence = seq;
            return _custom;
        }
    }

    public static void AddCustom(CliEntry entry)
    {
        entry.Id = "cust:" + Guid.NewGuid().ToString("N")[..10];
        entry.Category = string.IsNullOrWhiteSpace(entry.Category) ? "Kustom" : entry.Category;
        entry.IsCustom = true;
        if (entry.IsShortcut && string.IsNullOrEmpty(entry.KeystrokeSequence) && KeySequence.TryParse(entry.Code, out var seq, out _))
            entry.KeystrokeSequence = seq;
        CustomEntries.Insert(0, entry);
        SaveCustom();
    }

    public static void RemoveCustom(string id)
    {
        CustomEntries.RemoveAll(x => x.Id == id);
        SaveCustom();
    }

    private static void SaveCustom()
    {
        try { File.WriteAllText(CustomPath, JsonSerializer.Serialize(CustomEntries, new JsonSerializerOptions { WriteIndented = true })); } catch { }
    }

    public static IEnumerable<CliEntry> AllEntries() => CustomEntries.Concat(BuiltIn);

    private static CliEntry S(string id, string cat, string code, string title, string desc, string? seq = null, bool caution = false) =>
        new() { Id = id, Category = cat, Code = code, Title = title, Description = desc, IsShortcut = true, KeystrokeSequence = seq, IsCaution = caution };

    private static CliEntry C(string id, string cat, string code, string title, string desc, bool caution = false) =>
        new() { Id = id, Category = cat, Code = code, Title = title, Description = desc, IsShortcut = false, IsCaution = caution };

    public static readonly List<CliEntry> BuiltIn =
    [
        // ---- NANO EDITOR ----
        S("nano-save", "Nano", "Ctrl+O", "Simpan file (Write Out)", "Menyimpan perubahan ke disk tanpa keluar dari Nano (tekan Enter untuk konfirmasi nama).", "\u000f"),
        S("nano-exit", "Nano", "Ctrl+X", "Keluar dari Nano", "Menutup Nano (akan bertanya Y/N bila ada perubahan yang belum disimpan).", "\u0018"),
        S("nano-cut", "Nano", "Ctrl+K", "Cut / potong 1 baris", "Memotong seluruh baris tempat kursor berada (atau blok yang diseleksi) ke buffer.", "\u000b"),
        S("nano-paste", "Nano", "Ctrl+U", "Paste / uncut baris", "Menempelkan kembali baris/teks yang tadi dipotong (Ctrl+K) atau disalin (Alt+6).", "\u0015"),
        S("nano-copy", "Nano", "Alt+6", "Copy 1 baris", "Menyalin baris saat ini (atau blok seleksi) tanpa menghapusnya, lalu tempel dengan Ctrl+U.", "\u001b6"),
        S("nano-mark", "Nano", "Alt+A", "Mulai seleksi / blok teks", "Aktifkan penanda blok, geser panah untuk memilih banyak baris, lalu Ctrl+K (cut) atau Alt+6 (copy).", "\u001ba"),
        S("nano-search", "Nano", "Ctrl+W", "Cari teks (Where Is)", "Mencari kata atau kalimat di dalam file.", "\u0017"),
        S("nano-next", "Nano", "Alt+W", "Cari kecocokan berikutnya", "Melompat ke hasil pencarian berikutnya tanpa mengetik ulang kata kunci.", "\u001bw"),
        S("nano-replace", "Nano", "Ctrl+\\", "Cari & Ganti (Replace)", "Mencari teks lalu menggantinya satu per satu atau sekaligus (tekan A untuk All).", "\u001c"),
        S("nano-goto", "Nano", "Ctrl+_", "Lompat ke baris & kolom", "Masukkan nomor baris (mis. 120) untuk langsung melompat ke baris tersebut.", "\u001f"),
        S("nano-undo", "Nano", "Alt+U", "Undo (batalkan edit)", "Membatalkan perubahan terakhir di Nano.", "\u001bu"),
        S("nano-redo", "Nano", "Alt+E", "Redo (ulangi edit)", "Mengembalikan perubahan yang baru saja di-undo.", "\u001be"),
        S("nano-linenum", "Nano", "Alt+N", "Tampilkan nomor baris", "Menyalakan atau mematikan tampilan nomor baris di sisi kiri Nano.", "\u001bn"),
        S("nano-home", "Nano", "Ctrl+A / Ctrl+E", "Ke awal / akhir baris", "Ctrl+A memindahkan kursor ke awal baris, Ctrl+E ke ujung kanan baris.", "\u0001"),
        S("nano-help", "Nano", "Ctrl+G", "Buka panduan bantuan Nano", "Menampilkan daftar lengkap seluruh pintasan Nano.", "\u0007"),

        // ---- VIM EDITOR ----
        S("vim-insert", "Vim", "i / a / o", "Masuk mode Insert (ketik)", "i = sebelum kursor, a = sesudah kursor, o = buat baris baru di bawah & langsung ketik.", "i"),
        S("vim-normal", "Vim", "Esc", "Kembali ke Normal Mode", "Keluar dari mode ketik/visual agar bisa menjalankan perintah titik-dua (:w, dd, dll.).", "\u001b"),
        S("vim-save", "Vim", ":w", "Simpan file", "Menyimpan perubahan ke file tanpa keluar dari Vim.", "\u001b:w\r"),
        S("vim-wq", "Vim", ":wq  atau  ZZ", "Simpan & keluar", "Menyimpan perubahan lalu menutup Vim.", "\u001b:wq\r"),
        S("vim-qbang", "Vim", ":q!", "Keluar paksa tanpa simpan", "Membuang seluruh perubahan yang belum disimpan dan langsung keluar.", "\u001b:q!\r", caution: true),
        S("vim-sudow", "Vim", ":w !sudo tee %", "Simpan saat lupa buka pakai sudo", "Trik penyelamat ketika terlanjur mengedit file /etc tanpa sudo dan ditolak readonly.", "\u001b:w !sudo tee %\r"),
        S("vim-dd", "Vim", "dd", "Cut / hapus 1 baris", "Menghapus 1 baris penuh (dan menyimpannya di register, bisa ditempel dengan p). Gunakan 5dd untuk 5 baris.", "\u001bdd"),
        S("vim-yy", "Vim", "yy", "Copy (yank) 1 baris", "Menyalin 1 baris penuh (gunakan 5yy untuk 5 baris), lalu tekan p untuk paste.", "\u001byy"),
        S("vim-paste", "Vim", "p / P", "Paste sesudah / sebelum kursor", "p menempel di bawah baris saat ini; P menempel di atas baris saat ini.", "\u001bp"),
        S("vim-undo", "Vim", "u  dan  Ctrl+R", "Undo & Redo", "Tekan u di Normal mode untuk Undo; tekan Ctrl+R untuk Redo.", "\u001bu"),
        S("vim-search", "Vim", "/kata   (n / N)", "Cari teks maju & navigasi", "Ketik /kata lalu Enter; tekan n untuk hasil berikutnya, Shift+N untuk hasil sebelumnya.", "\u001b/"),
        S("vim-replace", "Vim", ":%s/lama/baru/gc", "Find & Replace seluruh file", "Mengganti 'lama' menjadi 'baru' di seluruh baris dengan konfirmasi (hapus c jika ingin langsung semua).", "\u001b:%s/"),
        S("vim-topbot", "Vim", "gg  /  G", "Lompat ke baris pertama / terakhir", "gg ke baris paling atas, Shift+G ke baris paling bawah, atau :100 ke baris 100.", "\u001bgg"),
        S("vim-num", "Vim", ":set number", "Tampilkan nomor baris", "Menampilkan nomor baris (:set nonumber untuk menyembunyikan).", "\u001b:set number\r"),
        S("vim-paste-mode", "Vim", ":set paste", "Mode tempel rapi (tanpa auto-indent rusak)", "Aktifkan sebelum paste kode panjang dari clipboard agar indentasi tidak berantakan.", "\u001b:set paste\r"),
        S("vim-visual", "Vim", "v / V / Ctrl+V", "Seleksi karakter / baris / kolom vertikal", "Ctrl+V sangat berguna untuk mengedit banyak baris sekaligus secara vertikal (mis. tambah tanda # komentar).", "\u0016"),
        S("vim-ciq", "Vim", "ci\"  /  ci(", "Ubah isi di dalam tanda kutip / kurung", "Langsung menghapus isi di dalam \"...\" atau (...) dan masuk mode Insert.", "\u001bci\""),

        // ---- SHORTCUT TERMINAL / BASH ----
        S("bash-ctrlc", "Bash", "Ctrl+C", "Batalkan perintah / proses (SIGINT)", "Menghentikan proses yang sedang berjalan atau membatalkan baris yang sedang diketik.", "\u0003"),
        S("bash-ctrll", "Bash", "Ctrl+L", "Bersihkan layar terminal", "Sama seperti mengetik clear, tetapi teks yang sedang diketik di prompt tetap utuh.", "\u000c"),
        S("bash-ctrlr", "Bash", "Ctrl+R", "Cari riwayat perintah mundur", "Ketik potongan perintah lama (mis. docker atau psql), tekan Ctrl+R lagi untuk mundur lebih jauh.", "\u0012"),
        S("bash-ctrla", "Bash", "Ctrl+A  /  Ctrl+E", "Kursor ke awal / akhir baris perintah", "Sangat berguna saat lupa mengetik sudo di depan perintah panjang: tekan Ctrl+A lalu ketik sudo.", "\u0001"),
        S("bash-ctrlu", "Bash", "Ctrl+U", "Potong dari kursor ke awal baris", "Menghapus cepat seluruh ketikan di sebelah kiri kursor (bisa ditempel balik pakai Ctrl+Y).", "\u0015"),
        S("bash-ctrlk", "Bash", "Ctrl+K", "Potong dari kursor ke akhir baris", "Menghapus seluruh ketikan dari posisi kursor sampai ujung kanan.", "\u000b"),
        S("bash-ctrlw", "Bash", "Ctrl+W", "Hapus 1 kata di sebelah kiri", "Menghapus per kata/argumen ke belakang tanpa menghapus seluruh baris.", "\u0017"),
        S("bash-altdot", "Bash", "Alt+.", "Sisipkan argumen terakhir perintah sebelumnya", "Contoh: habis mkdir /var/www/app, ketik cd lalu tekan Alt+. maka otomatis terisi /var/www/app!", "\u001b."),
        C("bash-sudobang", "Bash", "sudo !!", "Jalankan ulang perintah terakhir dengan sudo", "Penyelamat cepat saat perintah sebelumnya gagal karena 'Permission denied'."),
        S("bash-ctrlz", "Bash", "Ctrl+Z  (lalu fg / bg)", "Tidurkan proses sementara ke background", "Menjeda program aktif (mis. vim/top); ketik fg untuk kembali masuk, atau bg agar lanjut di latar.", "\u001a"),
        S("bash-ctrld", "Bash", "Ctrl+D", "Keluar sesi shell / logout (EOF)", "Keluar dari sesi root (sudo su -) atau menutup sesi SSH saat baris perintah kosong.", "\u0004"),

        // ---- UBUNTU DASAR & HAK AKSES ----
        C("ub-sudosu", "Ubuntu", "sudo su -", "Masuk ke root penuh (login shell)", "Berpindah menjadi user root lengkap dengan environment & home /root."),
        C("ub-sudoi", "Ubuntu", "sudo -i", "Shell interaktif root (standar Ubuntu)", "Alternatif bersih dari sudo su - menggunakan konfigurasi shell root."),
        C("ub-whoami", "Ubuntu", "whoami && id && hostname -I", "Cek identitas user, grup & IP server", "Menampilkan user aktif, daftar grup (sudo/docker), serta seluruh IP server."),
        C("ub-adduser", "Ubuntu", "sudo adduser nama_user && sudo usermod -aG sudo nama_user", "Buat user baru & beri hak sudo", "Membuat akun pengguna baru di Ubuntu beserta home folder dan akses administrator."),
        C("ub-chmod-ssh", "Ubuntu", "chmod 700 ~/.ssh && chmod 600 ~/.ssh/authorized_keys", "Perbaiki izin folder & file SSH", "Wajib jika login SSH key ditolak karena permission ~/.ssh terlalu terbuka."),
        C("ub-chown", "Ubuntu", "sudo chown -R www-data:www-data /var/www/html", "Ubah pemilik folder rekursif", "Mengatur kepemilikan direktori aplikasi web ke user/grup web server."),
        C("ub-ls", "Ubuntu", "ls -lah --color=auto", "Daftar isi folder lengkap + file tersembunyi", "Menampilkan izin, pemilik, ukuran terbaca manusia (KB/MB/GB), dan dotfile."),
        C("ub-find", "Ubuntu", "find /etc /var -iname \"*nginx*\" 2>/dev/null", "Cari file/folder berdasarkan nama", "Mencari lokasi file konfigurasi tanpa terganggu pesan Permission denied."),
        C("ub-grep", "Ubuntu", "grep -rnI \"kata_kunci\" /etc/nginx/", "Cari isi teks di dalam banyak file", "Menampilkan nama file & nomor baris yang memuat teks tersebut (-I melewati file biner)."),
        C("ub-tar-c", "Ubuntu", "tar -czvf backup-$(date +%F).tar.gz nama_folder/", "Kompres folder ke .tar.gz", "Membuat arsip terkompresi lengkap dengan tanggal hari ini."),
        C("ub-tar-x", "Ubuntu", "tar -xzvf arsip.tar.gz", "Ekstrak file .tar.gz", "Membongkar arsip .tar.gz ke direktori saat ini (tambahkan -C /tujuan untuk folder lain)."),
        C("ub-rsync", "Ubuntu", "rsync -avzP /sumber/ user@10.10.1.5:/tujuan/", "Sinkronisasi / copy folder cepat via SSH", "Menyalin folder besar dengan kompresi, progress bar, dan bisa dilanjutkan bila terputus."),
        C("ub-tz", "Ubuntu", "sudo timedatectl set-timezone Asia/Makassar && timedatectl", "Atur zona waktu server (WITA)", "Mengubah timezone server Linux (ganti Asia/Jakarta untuk WIB atau Asia/Jayapura untuk WIT)."),

        // ---- PAKET & UPDATE ----
        C("pkg-update", "Paket", "sudo apt update && sudo apt upgrade -y", "Update daftar & perbarui semua paket Ubuntu", "Memperbarui seluruh paket sistem tanpa konfirmasi manual.", caution: true),
        C("pkg-list", "Paket", "apt list --upgradable", "Lihat daftar paket yang belum di-update", "Mengecek paket apa saja yang memiliki versi baru tanpa menginstalnya."),
        C("pkg-install", "Paket", "sudo apt install -y curl git htop unzip net-tools", "Instal peralatan standar admin server", "Memasang utilitas dasar yang sering dibutuhkan di server Ubuntu baru."),
        C("pkg-clean", "Paket", "sudo apt autoremove -y && sudo apt clean", "Bersihkan paket sisa & cache apt", "Menghemat ruang disk dengan menghapus dependensi tak terpakai dan cache .deb."),
        C("pkg-reboot", "Paket", "ls -l /var/run/reboot-required && cat /var/run/reboot-required.pkgs", "Cek apakah server butuh reboot pasca update", "Menampilkan paket (mis. kernel/libc) yang meminta server di-restart."),
        C("pkg-os", "Paket", "cat /etc/os-release && uname -r", "Cek versi distro Ubuntu/Linux & versi Kernel", "Informasi lengkap nama rilis OS dan kernel yang sedang aktif."),

        // ---- SERVICE, PROSES & LOG ----
        C("svc-status", "Service", "sudo systemctl status nginx --no-pager -l", "Cek status service systemd", "Melihat apakah service aktif/mati beserta potongan log terakhirnya."),
        C("svc-restart", "Service", "sudo systemctl restart nginx", "Restart service", "Memulai ulang layanan setelah perubahan konfigurasi.", caution: true),
        C("svc-reload", "Service", "sudo nginx -t && sudo systemctl reload nginx", "Tes config Nginx lalu reload tanpa downtime", "Memastikan sintaks Nginx bebas error sebelum memuat ulang konfigurasi."),
        C("svc-failed", "Service", "systemctl --failed", "Lihat semua service yang gagal / crash", "Mendeteksi cepat layanan sistem yang sedang bermasalah."),
        C("svc-logf", "Service", "sudo journalctl -u nginx -f -n 100", "Pantau log service secara live (follow)", "Menampilkan 100 baris terakhir lalu terus memantau log baru yang masuk (Ctrl+C untuk berhenti)."),
        C("svc-logerr", "Service", "sudo journalctl -p err -b --no-pager", "Lihat semua log error sejak boot terakhir", "Sangat efektif untuk investigasi masalah server setelah restart."),
        C("svc-vacuum", "Service", "sudo journalctl --vacuum-size=500M", "Pangkas log systemd yang membengkak", "Membatasi ukuran jurnal log sistem maksimal 500 MB."),
        C("svc-topmem", "Service", "ps aux --sort=-%mem | head -n 15", "15 proses pemakan RAM terbesar", "Mengurutkan proses yang paling banyak memakai memori saat ini."),
        C("svc-topcpu", "Service", "ps aux --sort=-%cpu | head -n 15", "15 proses pemakan CPU tertinggi", "Mengurutkan proses yang paling membebani prosesor saat ini."),

        // ---- JARINGAN, PORT & FIREWALL ----
        C("net-ports", "Jaringan", "sudo ss -tulpn", "Daftar semua port terbuka & nama prosesnya", "Pengganti modern netstat -tulpn untuk mengecek port TCP/UDP yang sedang listening."),
        C("net-lsof", "Jaringan", "sudo lsof -i :8080", "Cek aplikasi apa yang memakai port tertentu", "Menemukan PID proses yang sedang menduduki port (mis. 8080)."),
        C("net-ip", "Jaringan", "ip -br -c a && ip route", "Ringkasan alamat IP & tabel routing", "Menampilkan daftar interface, status UP/DOWN, IP, dan default gateway dengan rapi."),
        C("net-ufw", "Jaringan", "sudo ufw status numbered", "Lihat aturan firewall UFW bernomor", "Memudahkan pengecekan atau penghapusan aturan firewall berdasarkan nomor urut."),
        C("net-ufw-allow", "Jaringan", "sudo ufw allow 443/tcp comment 'HTTPS'", "Buka port di firewall UFW", "Mengizinkan trafik masuk pada port tertentu disertai catatan komentar."),
        C("net-curl", "Jaringan", "curl -I -L -k https://localhost", "Cek response header HTTP/HTTPS & redirect", "Menguji apakah web server merespons 200/301/502 secara lokal."),
        C("net-nc", "Jaringan", "nc -zv 10.10.1.20 5432", "Tes koneksi port ke server lain (tanpa telnet)", "Memastikan apakah port database/service di server lain bisa dijangkau dari server ini."),
        C("net-dns", "Jaringan", "resolvectl status || cat /etc/resolv.conf", "Cek konfigurasi DNS server aktif", "Memeriksa nameserver yang sedang dipakai oleh server."),

        // ---- DISK, STORAGE & MEMORI ----
        C("dsk-df", "Disk", "df -hT -x tmpfs -x devtmpfs", "Cek sisa kapasitas semua partisi disk", "Menampilkan ukuran total, terpakai, sisa, persentase, dan jenis filesystem."),
        C("dsk-du", "Disk", "sudo du -xh --max-depth=1 / | sort -hr | head -n 15", "Cari folder pemakan disk terbesar di /", "Andalan utama saat disk server penuh 100% untuk melacak direktori penyebabnya."),
        C("dsk-bigfiles", "Disk", "sudo find / -xdev -type f -size +200M -exec ls -lh {} + 2>/dev/null", "Cari semua file berukuran > 200 MB", "Menemukan file log, backup liar, atau core dump raksasa yang tersembunyi."),
        C("dsk-truncate", "Disk", "sudo truncate -s 0 /var/log/syslog", "Kosongkan isi file log tanpa menghapus file", "Membebaskan ruang disk seketika tanpa merusak file descriptor aplikasi yang sedang menulis.", caution: true),
        C("dsk-free", "Disk", "free -h && swapon --show", "Cek pemakaian RAM, Cache & Swap", "Melihat memori tersedia (available) dan penggunaan swap."),
        C("dsk-lsblk", "Disk", "lsblk -f", "Lihat struktur disk fisik, partisi & UUID", "Menampilkan pohon disk blok, titik mount, dan tipe partisi."),

        // ---- DOCKER & CONTAINER ----
        C("dk-ps", "Docker", "docker ps -a --format \"table {{.Names}}\\t{{.Status}}\\t{{.Ports}}\"", "Daftar ringkas semua container & port", "Menampilkan nama container, status sehat/mati, dan pemetaan port secara rapi."),
        C("dk-logs", "Docker", "docker logs -f --tail 100 nama_container", "Lihat log container secara live", "Menampilkan 100 baris terakhir dan mengikuti log baru container."),
        C("dk-exec", "Docker", "docker exec -it nama_container sh", "Masuk ke shell di dalam container", "Ganti sh dengan bash bila image container berbasis Ubuntu/Debian."),
        C("dk-stats", "Docker", "docker stats --no-stream", "Cek pemakaian CPU & RAM tiap container", "Snapshot penggunaan resource seluruh container yang berjalan."),
        C("dk-comp", "Docker", "docker compose pull && docker compose up -d", "Update image & jalankan ulang Docker Compose", "Menarik image terbaru lalu memperbarui container yang berubah di background."),
        C("dk-prune", "Docker", "docker image prune -f", "Bersihkan dangling image Docker tak terpakai", "Menghapus image yatim sisa build lama tanpa menyentuh container aktif."),

        // ---- DATABASE & GIT CLI ----
        C("db-psql", "Database", "sudo -u postgres psql", "Masuk ke konsol PostgreSQL sebagai superuser", "Ketik \\l untuk daftar DB, \\c nama_db untuk pindah DB, \\dt untuk daftar tabel, \\q untuk keluar."),
        C("db-mysql", "Database", "sudo mysql -u root -p", "Masuk ke konsol MySQL / MariaDB", "Ketik SHOW DATABASES; USE nama_db; SHOW TABLES; EXIT;."),
        C("db-pgdump", "Database", "sudo -u postgres pg_dump -Fc nama_db > backup-$(date +%F).dump", "Backup database PostgreSQL (format custom terkompresi)", "Format terbaik untuk direstore cepat menggunakan pg_restore."),
        C("db-mydump", "Database", "mysqldump -u root -p --single-transaction nama_db | gzip > backup-$(date +%F).sql.gz", "Backup MySQL/MariaDB tanpa mengunci tabel", "Aman dijalankan pada database InnoDB produksi dan langsung dikompresi gzip."),
        C("git-st", "Database", "git status -sb && git log --oneline --graph -n 10", "Status branch & 10 commit terakhir", "Ringkasan cepat kondisi repositori Git di server."),

        // ---- KEAMANAN, AUDIT & CSIRT ----
        C("sec-who", "Keamanan", "w && last -a -n 15", "Cek siapa yang sedang login & 15 riwayat login terakhir", "Melihat sesi SSH aktif saat ini beserta IP asal login sebelumnya."),
        C("sec-brute", "Keamanan", "sudo grep \"Failed password\" /var/log/auth.log | awk '{print $(NF-3)}' | sort | uniq -c | sort -nr | head -n 15", "Top 15 IP penyerang brute-force SSH", "Merekap jumlah percobaan login gagal terbanyak per alamat IP di Ubuntu/Debian."),
        C("sec-acc", "Keamanan", "sudo grep \"Accepted \" /var/log/auth.log | tail -n 25", "25 login SSH yang berhasil terakhir", "Memeriksa akun dan IP mana saja yang berhasil masuk ke server."),
        C("sec-f2b", "Keamanan", "sudo fail2ban-client status sshd", "Cek daftar IP yang diblokir Fail2Ban", "Melihat jumlah serangan gagal dan daftar IP yang sedang di-ban."),
        C("sec-ssl", "Keamanan", "echo | openssl s_client -connect localhost:443 2>/dev/null | openssl x509 -noout -subject -issuer -dates", "Cek penerbit & masa berlaku sertifikat SSL", "Memastikan kapan sertifikat TLS kedaluwarsa langsung dari CLI."),
        C("sec-cron", "Keamanan", "crontab -l ; ls -la /etc/cron* /var/spool/cron/crontabs 2>/dev/null", "Audit seluruh jadwal Cron (cek backdoor/persistence)", "Langkah standar investigasi insiden CSIRT untuk memeriksa task terjadwal mencurigakan."),
        C("sec-suid", "Keamanan", "sudo find / -perm -4000 -type f 2>/dev/null", "Audit file ber-izin SUID root", "Mendeteksi binary yang dapat dieksekusi dengan hak root."),
        C("sec-sha", "Keamanan", "sha256sum nama_file", "Hitung hash SHA-256 file (verifikasi integritas / IOC)", "Mencocokkan keaslian paket atau sampel artefak insiden."),
    ];
}

/// <summary>
/// Ubah teks shortcut (mis. "Ctrl+T", "Alt+B", "Esc :wq Enter", "Ctrl+X Ctrl+S", "F5", "Shift+Tab") menjadi
/// urutan byte terminal (xterm/VT) yang bisa dikirim langsung ke sesi aktif.
/// Bagian dipisah spasi atau koma; bagian yang bukan nama tombol dikirim apa adanya sebagai teks.
/// </summary>
internal static class KeySequence
{
    private static readonly Dictionary<string, string> Named = new(StringComparer.OrdinalIgnoreCase)
    {
        ["esc"] = "\u001b", ["escape"] = "\u001b",
        ["enter"] = "\r", ["return"] = "\r", ["ret"] = "\r",
        ["tab"] = "\t",
        ["space"] = " ", ["spasi"] = " ",
        ["backspace"] = "\u007f", ["bksp"] = "\u007f",
        ["delete"] = "\u001b[3~", ["del"] = "\u001b[3~",
        ["insert"] = "\u001b[2~", ["ins"] = "\u001b[2~",
        ["up"] = "\u001b[A", ["down"] = "\u001b[B", ["right"] = "\u001b[C", ["left"] = "\u001b[D",
        ["↑"] = "\u001b[A", ["↓"] = "\u001b[B", ["→"] = "\u001b[C", ["←"] = "\u001b[D",
        ["home"] = "\u001b[H", ["end"] = "\u001b[F",
        ["pgup"] = "\u001b[5~", ["pageup"] = "\u001b[5~", ["pgdn"] = "\u001b[6~", ["pagedown"] = "\u001b[6~",
        ["f1"] = "\u001bOP", ["f2"] = "\u001bOQ", ["f3"] = "\u001bOR", ["f4"] = "\u001bOS",
        ["f5"] = "\u001b[15~", ["f6"] = "\u001b[17~", ["f7"] = "\u001b[18~", ["f8"] = "\u001b[19~",
        ["f9"] = "\u001b[20~", ["f10"] = "\u001b[21~", ["f11"] = "\u001b[23~", ["f12"] = "\u001b[24~",
    };

    // Tombol kursor dengan modifier xterm: ESC [ 1 ; <1 + Shift(1) + Alt(2) + Ctrl(4)> <huruf>
    private static readonly Dictionary<string, char> Cursor = new(StringComparer.OrdinalIgnoreCase)
    {
        ["up"] = 'A', ["down"] = 'B', ["right"] = 'C', ["left"] = 'D', ["home"] = 'H', ["end"] = 'F',
    };

    public static bool TryParse(string? text, out string seq, out string error)
    {
        seq = ""; error = "";
        var parts = (text ?? "").Split([' ', ','], StringSplitOptions.RemoveEmptyEntries);
        if (parts.Length == 0) { error = "Shortcut masih kosong"; return false; }
        var sb = new System.Text.StringBuilder();
        foreach (var part in parts)
        {
            if (!TryParseOne(part, out var one, out error)) return false;
            sb.Append(one);
        }
        seq = sb.ToString();
        return true;
    }

    private static bool TryParseOne(string part, out string seq, out string error)
    {
        seq = ""; error = "";
        // Pisah "Ctrl+Shift+T"; tombol terakhir boleh '+' atau '-' (mis. "Ctrl+-")
        var tokens = new List<string>();
        var rest = part;
        while (true)
        {
            var i = rest.IndexOfAny(['+', '-'], 1);
            if (i <= 0 || i == rest.Length - 1) { tokens.Add(rest); break; }
            tokens.Add(rest[..i]);
            rest = rest[(i + 1)..];
        }
        bool ctrl = false, alt = false, shift = false;
        foreach (var m in tokens.Take(tokens.Count - 1))
        {
            switch (m.ToLowerInvariant())
            {
                case "ctrl" or "control" or "ctl": ctrl = true; break;
                case "alt" or "meta" or "option" or "opt": alt = true; break;
                case "shift": shift = true; break;
                default:
                    // Bukan kombinasi tombol (mis. "--help" atau "a-b"): kirim sebagai teks
                    seq = part; return true;
            }
        }
        var key = tokens[^1];
        // Notasi caret: ^X
        if (tokens.Count == 1 && key.Length == 2 && key[0] == '^') { ctrl = true; key = key[1..]; }
        if (!(ctrl || alt || shift))
        {
            seq = Named.TryGetValue(key, out var n) ? n : key; // teks biasa (mis. ":wq") dikirim apa adanya
            return true;
        }

        if (Cursor.TryGetValue(key, out var fin))
        {
            int mod = 1 + (shift ? 1 : 0) + (alt ? 2 : 0) + (ctrl ? 4 : 0);
            seq = $"\u001b[1;{mod}{fin}";
            return true;
        }
        if (key.Equals("tab", StringComparison.OrdinalIgnoreCase) && shift && !ctrl)
        {
            seq = (alt ? "\u001b" : "") + "\u001b[Z";
            return true;
        }

        string core;
        if (key.Length > 1 && Named.TryGetValue(key, out var named))
        {
            if (ctrl && key.Equals("space", StringComparison.OrdinalIgnoreCase)) core = "\0";
            else if (ctrl || shift) { error = $"Kombinasi {part} tidak didukung terminal"; return false; }
            else core = named;
        }
        else if (key.Length == 1)
        {
            var c = key[0];
            if (ctrl)
            {
                var u = char.ToUpperInvariant(c);
                if (u is >= 'A' and <= 'Z') core = ((char)(u - 'A' + 1)).ToString();
                else core = c switch
                {
                    '@' or '2' or ' ' => "\0",
                    '[' or '3' => "\u001b",
                    '\\' or '4' => "\u001c",
                    ']' or '5' => "\u001d",
                    '^' or '6' => "\u001e",
                    '_' or '-' or '7' or '/' => "\u001f",
                    '?' or '8' => "\u007f",
                    _ => "",
                };
                if (core.Length == 0) { error = $"Ctrl+{c} tidak punya kode terminal"; return false; }
            }
            else core = shift ? char.ToUpperInvariant(c).ToString() : c.ToString();
        }
        else { error = $"Tombol “{key}” tidak dikenal"; return false; }

        seq = (alt ? "\u001b" : "") + core;
        return true;
    }

    /// <summary>Teks tampilan untuk tombol yang ditekan di kotak perekam (mis. "Ctrl+Shift+Up"); null bila tidak didukung.</summary>
    public static string? Describe(Windows.System.VirtualKey k, bool ctrl, bool alt, bool shift)
    {
        string? key = k switch
        {
            >= Windows.System.VirtualKey.A and <= Windows.System.VirtualKey.Z => ((char)('A' + (k - Windows.System.VirtualKey.A))).ToString(),
            >= Windows.System.VirtualKey.Number0 and <= Windows.System.VirtualKey.Number9 => ((char)('0' + (k - Windows.System.VirtualKey.Number0))).ToString(),
            >= Windows.System.VirtualKey.F1 and <= Windows.System.VirtualKey.F12 => "F" + (1 + (k - Windows.System.VirtualKey.F1)),
            Windows.System.VirtualKey.Escape => "Esc",
            Windows.System.VirtualKey.Enter => "Enter",
            Windows.System.VirtualKey.Tab => "Tab",
            Windows.System.VirtualKey.Space => "Space",
            Windows.System.VirtualKey.Back => "Backspace",
            Windows.System.VirtualKey.Delete => "Delete",
            Windows.System.VirtualKey.Insert => "Insert",
            Windows.System.VirtualKey.Up => "Up",
            Windows.System.VirtualKey.Down => "Down",
            Windows.System.VirtualKey.Left => "Left",
            Windows.System.VirtualKey.Right => "Right",
            Windows.System.VirtualKey.Home => "Home",
            Windows.System.VirtualKey.End => "End",
            Windows.System.VirtualKey.PageUp => "PgUp",
            Windows.System.VirtualKey.PageDown => "PgDn",
            (Windows.System.VirtualKey)189 => "-",   // VK_OEM_MINUS
            (Windows.System.VirtualKey)219 => "[",   // VK_OEM_4
            (Windows.System.VirtualKey)220 => "\\",  // VK_OEM_5
            (Windows.System.VirtualKey)221 => "]",   // VK_OEM_6
            (Windows.System.VirtualKey)191 => "/",   // VK_OEM_2
            _ => null,
        };
        if (key == null) return null;
        var p = new List<string>();
        if (ctrl) p.Add("Ctrl");
        if (alt) p.Add("Alt");
        if (shift) p.Add("Shift");
        p.Add(key);
        return string.Join("+", p);
    }
}
