using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using Microsoft.UI;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace GoShell;

/// <summary>
/// Panduan Penggunaan GoShell interaktif (dapat dibuka dari modal Tentang → "Bantuan &amp; Panduan").
/// Disusun berurutan dari syarat sistem, instalasi, hingga penggunaan seluruh modul &amp; pintasan keyboard.
/// </summary>
internal static class HelpDialog
{
    private sealed record HelpBlock(string Heading, string[] Points, string? Tip = null, string? Warning = null);
    private sealed record HelpChapter(string Id, string Title, string Glyph, string Tint, string Summary, HelpBlock[] Blocks);

    private static readonly HelpChapter[] Chapters =
    [
        new(
            "start", "1. Syarat & Memulai", G.Sparkle, Theme.Accent,
            "Kebutuhan sistem, instalasi, pembuatan Vault terenkripsi, dan membuka kunci dengan Windows Hello.",
            [
                new("Syarat & Kebutuhan Sistem", [
                    "Sistem Operasi: Windows 10 (versi 2004 / build 19041) atau Windows 11 (x64 / ARM64).",
                    "OpenSSH Client bawaan Windows (untuk sesi terminal SSH). Jika belum aktif: buka Settings Windows → System → Optional features → pasang \"OpenSSH Client\".",
                    "Microsoft Edge WebView2 Runtime (sudah terpasang otomatis di Windows 11 dan Windows 10 terbaru).",
                    "Opsional: FortiClient VPN atau Palo Alto GlobalProtect bila server kantor berada di balik jaringan VPN.",
                    "Opsional: Akun GoCloud/Nextcloud dan/atau Google Drive bila ingin menyinkronkan Vault antar perangkat atau memakai fitur Team.",
                ]),
                new("Langkah Awal Saat Pertama Kali Membuka GoShell", [
                    "1. Jalankan installer GoShell (dipasang per-user di %LOCALAPPDATA%\\Programs\\GoShell tanpa perlu hak Administrator).",
                    "2. Pilih \"Buat Vault Baru\" lalu buat Master Password yang kuat — seluruh host, password, SSH key, database, dan koleksi API dienkripsi lokal memakai Argon2id + XChaCha20-Poly1305.",
                    "3. Atau pilih \"Pulihkan dari Cloud\" jika Anda sudah pernah menyinkronkan Vault GoShell di GoCloud/Nextcloud atau Google Drive pada perangkat lain.",
                    "4. Aktifkan Windows Hello (PIN / Sidik Jari / Wajah) di menu Akun agar membuka kunci Vault jauh lebih cepat namun tetap aman (kunci dibungkus lewat TPM).",
                ], Tip: "Master Password tidak pernah dikirim ke server mana pun. Pastikan Anda mengingatnya atau menyimpannya di tempat aman karena tidak ada fitur reset password dari server."),
            ]),

        new(
            "hosts", "2. Hosts, SSH, JumpServer & VPN", G.Server, "#3B82F6",
            "Mengelola daftar server, impor massal, koneksi melalui Bastion JumpServer (Koko + MFA), dan integrasi VPN.",
            [
                new("Menambah & Mengelompokkan Server", [
                    "Klik tombol \"+ Baru\" (atau Ctrl+N) untuk menambahkan server SSH (Hostname/IP, Port, Username, Password / SSH Key / Agent, Grup, Tag, Warna, hingga Jump Host / Proxy SOCKS5/HTTP).",
                    "Gunakan ikon di kanan atas halaman Hosts untuk mengganti tampilan Grid/List, pengelompokan per Grup/OS, menyembunyikan alamat IP (mode presentasi), menyegarkan status online, atau mengecek paket update seluruh server.",
                    "Klik 2× kartu host untuk langsung terhubung; tahan Ctrl+Klik beberapa kartu lalu pilih \"Connect semua\" untuk membuka banyak server sekaligus.",
                ]),
                new("Impor Massal & Bastion JumpServer (Gateway Koko)", [
                    "Klik ikon Impor (panah atas) di header Hosts untuk mengimpor otomatis dari ~/.ssh/config, file CSV, atau Sinkron Aset dari JumpServer.",
                    "Pada dialog JumpServer, masukkan URL Web JumpServer, Username, dan Password (+ MFA/OTP) atau Private Token. GoShell otomatis menarik seluruh server yang diizinkan dan membuat kartu berformat Gateway Koko (user#akun@ip port 2222).",
                    "Hak akses terpusat, audit perintah, dan rekaman video JumpServer tetap berjalan 100%, termasuk popup kode MFA/OTP di Terminal, SFTP, maupun Database.",
                ]),
                new("Detektor VPN FortiClient & GlobalProtect", [
                    "Ikon perisai di header Hosts menampilkan status VPN secara live: hijau (tersambung + IP tunnel) atau oranye (belum tersambung).",
                    "Klik ikon perisai untuk langsung membuka aplikasi FortiClient atau GlobalProtect tanpa keluar dari GoShell.",
                    "Host bertanda tag \"vpn\", \"forticlient\", \"globalprotect\", atau \"jumpserver\" akan menampilkan pengingat otomatis jika VPN belum aktif.",
                ]),
            ]),

        new(
            "terminal", "3. Terminal, Broadcast & Auto-Sudo", G.Terminal, "#10B981",
            "Terminal modern berbasis xterm.js + ConPTY dengan Split Pane, Broadcast, Auto-Sudo, Info Server, dan Rekam Sesi.",
            [
                new("Mode Linux (PuTTY/Termius) vs Windows & Split Pane", [
                    "Secara default aktif Mode Terminal Linux: blok teks = salin otomatis, klik kanan / tengah = tempel, Shift+Klik kanan = menu konteks, Ctrl+C = interrupt.",
                    "Klik kanan tab terminal → \"Tampilkan berdampingan (Split)\" untuk membuka hingga 4 terminal sekaligus dalam satu layar (kiri-kanan, atas-bawah, atau grid 2×2).",
                    "Aktifkan \"Broadcast\" di toolbar atas untuk mengetik perintah yang sama ke semua panel split / semua terminal aktif secara bersamaan.",
                ], Warning: "Berhati-hatilah saat Broadcast aktif — setiap perintah yang diketik langsung berjalan di seluruh server tujuan."),
                new("Isi Otomatis Password sudo (Auto-Sudo)", [
                    "Saat Anda menjalankan perintah seperti `sudo su -` atau `sudo apt update` pada host yang menyimpan password di Vault, GoShell otomatis mendeteksi prompt `[sudo] password for ...:` dan mengisikan password host.",
                    "Demi keamanan, pengisian otomatis hanya dilakukan maksimal 1× per perintah sudo agar tidak terjadi loop apabila password berbeda. Pengaturan dapat dimatikan di Akun → Terminal.",
                ]),
                new("Info Server, Rekam Sesi & Upload Drag-and-Drop", [
                    "Klik \"Info server\" (Ctrl+Shift+I) di kanan atas terminal untuk memantau CPU, RAM, Disk, dan Uptime server secara real-time.",
                    "Seret file/folder dari Windows Explorer langsung ke layar terminal untuk mengunggahnya otomatis lewat SFTP ke folder kerja terminal.",
                    "Klik kanan terminal → \"Rekam sesi ke file\" untuk menyimpan rekaman terminal terenkripsi AES-256-GCM yang dapat diputar ulang kapan saja di Akun → Penyimpanan log.",
                ]),
            ]),

        new(
            "dict", "4. Kamus CLI & Snippets", "\uE82D", "#14B8A6",
            "Referensi interaktif 100+ perintah & shortcut Linux serta manajemen Snippets Global / khusus server tertentu.",
            [
                new("Kamus CLI & Shortcut Interaktif", [
                    "Buka halaman penuh dari menu sidebar \"Kamus CLI\" atau buka panel cepat di kanan atas terminal lewat tombol \"Kamus\" (Ctrl+Shift+K).",
                    "Tersedia 100+ referensi terkelompok: Nano Editor, Vim Editor, Shortcut Bash, Ubuntu & Root, Paket, Service & Log, Jaringan & Firewall, Disk & Memori, Docker, Database/Git, dan CSIRT.",
                    "Klik tombol \"Kirim\" untuk langsung mengirimkan shortcut kontrol (mis. Ctrl+U, Ctrl+K, Ctrl+O di Nano) ke editor yang sedang terbuka di terminal aktif, \"Tempel\" untuk menaruh perintah tanpa Enter, atau \"Jalankan ↵\".",
                    "Tandai entri favorit dengan ikon bintang ★ atau klik \"+\" untuk menambahkan kamus kustom Anda sendiri.",
                ]),
                new("Snippets (Global vs Server Tertentu & Parameter Dinamis)", [
                    "Simpan perintah yang sering dipakai di menu Snippets. Saat membuat/mengedit snippet, pilih cakupan \"Global (Semua Server)\" atau \"Server Tertentu\".",
                    "Menu \"Snippet ▾\" di toolbar terminal otomatis hanya menampilkan snippet yang cocok dengan server aktif (snippet khusus server ditandai ★ di posisi paling atas).",
                    "Gunakan sintaks `{{nama_param}}` atau `{{nama_param=nilai_awal}}` (mis. `sudo journalctl -u {{service=nginx}} -n {{baris=100}}`) agar GoShell memunculkan form isian parameter sebelum dijalankan.",
                ]),
            ]),

        new(
            "sftp", "5. SFTP & Editor Bawaan", G.Folder, "#06B6D4",
            "Transfer file dua panel (Lokal ↔ Server) dengan editor teks bawaan yang aman dan sinkronisasi folder terminal.",
            [
                new("Transfer File & Folder", [
                    "Buka menu SFTP (atau klik kanan tab terminal → \"Buka SFTP di folder ini\") untuk menampilkan panel Lokal di kiri dan Server di kanan.",
                    "Mendukung unggah/unduh banyak file maupun seluruh folder lengkap dengan bilah progres dan tombol Batal.",
                    "Klik kanan berkas/folder di sisi server untuk mengganti nama, mengubah izin akses (`chmod`), menghapus, atau melihat detail.",
                ]),
                new("Edit File Remote Langsung", [
                    "Pilih \"Edit di GoShell…\" untuk menyunting file konfigurasi (`.conf`, `.env`, `.sh`, `.yml`, dll.) langsung di editor multi-baris bawaan dengan fitur Cari dan Simpan (`Ctrl+S`).",
                    "Atau pilih \"Buka dengan…\" untuk menyunting di editor eksternal (mis. VS Code / Notepad++); setiap kali Anda menyimpan di editor tersebut, GoShell otomatis mengunggahnya kembali ke server.",
                ], Tip: "Demi keamanan, file remote berekstensi executable/skrip berbahaya (.exe, .bat, .ps1, .msi) tidak pernah dieksekusi langsung saat dibuka, dan folder sementara selalu dibersihkan otomatis saat Vault dikunci."),
            ]),

        new(
            "db", "6. Database Multi-Tab & Fitur DBX", G.Database, "#F97316",
            "Klien database native (7 engine + 23 preset cloud) dengan Multi-Tab 2 Lapis, Impor Navicat/TablePlus/DBX, Explain Plan, Redis Workspace, dan Schema Diff.",
            [
                new("Multi-Tab 2 Lapis & Koneksi via SSH Tunnel", [
                    "Mendukung PostgreSQL, MySQL, MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse, serta preset Supabase, Neon, RDS, CockroachDB, TiDB, dll. — langsung, TLS terverifikasi, atau lewat Tunnel SSH.",
                    "Lapis Atas (Tab Koneksi): buka banyak server database berbeda sekaligus; klik \"+ Koneksi\" untuk menambah tab lain tanpa menutup koneksi yang aktif.",
                    "Lapis Dalam (Sub-Tab): tahan Ctrl+Klik (atau klik kanan → \"Buka di Tab Baru\") pada tabel untuk membuka beberapa tabel dan lembar \"+ SQL\" berdampingan.",
                ]),
                new("Impor Koneksi & Pratinjau File Lokal", [
                    "Klik ikon Impor di header Database untuk memindai otomatis instalasi TablePlus, DBeaver, atau DBX lokal; menempel Connection URI / `.env` (`postgres://...`); atau mengimpor file Navicat `.ncx` (termasuk dekripsi password & SSH tunnel otomatis).",
                    "Klik ikon Pratinjau File untuk langsung membuka & memeriksa isi file `.csv`, `.json`, atau `.sqlite` lokal tanpa server database.",
                ]),
                new("Editing Inline, Keamanan SQL, EXPLAIN, Redis & Schema Diff", [
                    "Klik 2× sel tabel untuk edit inline (kuning), tombol \"Tambah Baris → + Ke Staging\" (hijau), atau klik kanan hapus baris (merah); pratinjau SQL dan simpan sekaligus dengan `Ctrl+S`.",
                    "Destructive SQL Guard otomatis meminta konfirmasi sebelum menjalankan `DROP`, `TRUNCATE`, `ALTER`, atau `DELETE`/`UPDATE` tanpa `WHERE`.",
                    "Blok sebagian kueri lalu tekan `Ctrl+Enter` untuk menjalankan teks terpilih saja, atau klik \"Explain\" untuk melihat rencana eksekusi & peringatan Full Table Scan.",
                    "Koneksi Redis otomatis membuka Redis Key Browser (`SCAN` non-blocking, badge tipe, editor TTL & pretty JSON). Gunakan tombol \"Schema Diff\" di tab atas untuk membandingkan struktur 2 database SQL sekaligus men-generate skrip `ALTER/CREATE`, serta tab \"Diagram (ERD/UML)\" untuk ekspor PNG/SVG/PDF/Mermaid.",
                ]),
            ]),

        new(
            "api", "7. API Client (ala Postman)", G.Globe, "#EC4899",
            "Uji REST & GraphQL API terenkripsi di Vault dengan Environment, OAuth 2.0, Cookie Jar, Runner, dan Tunnel SOCKS5.",
            [
                new("Koleksi, Environment & Variabel Dinamis", [
                    "Kelola koleksi endpoint dalam multi-tab; impor & ekspor koleksi Postman v2.1 maupun spesifikasi OpenAPI 3.0.",
                    "Atur Environment (Development / Staging / Production) memakai `{{variabel}}`, tandai variabel sensitif sebagai Secret (disamarkan), dan pakai variabel dinamis (`{{$guid}}`, `{{$timestamp}}`, `{{$isoTimestamp}}`, `{{$randomInt}}`).",
                    "Mendukung Auth Bearer, Basic, API Key, serta helper OAuth 2.0 Token; Body JSON, Raw, GraphQL, `x-www-form-urlencoded`, dan `multipart/form-data` (upload file).",
                ]),
                new("Runner, Proxy Internal & Generator Kode", [
                    "Tambahkan Assertions (status code, JSON path, waktu respons) lalu jalankan seluruh koleksi lewat Collection Runner.",
                    "Arahkan request ke API internal kantor lewat Proxy / Tunnel SOCKS5 GoShell secara native (`SocketsHttpHandler`).",
                    "Ekstrak nilai JSON respons langsung ke `{{variabel}}`, periksa Cookie Jar, salin potongan kode dalam 6 bahasa (cURL, Python, JavaScript, Go, C#, PHP), atau bagikan koleksi API ke Team.",
                ]),
            ]),

        new(
            "keys", "8. Keychain & Port Forwarding", G.Key, "#F59E0B",
            "Kelola pasangan kunci SSH Ed25519/RSA terenkripsi dan terowongan port forwarding dengan auto-reconnect.",
            [
                new("Keychain (SSH Keys)", [
                    "Buat kunci SSH Ed25519 baru langsung di GoShell atau impor kunci OpenSSH (`id_rsa`, `id_ed25519`), PEM (RSA PKCS#1 / PKCS#8 / EC), atau PuTTY `.ppk` (v2/v3) beserta passphrase-nya.",
                    "Salin kunci publik satu klik untuk ditempel ke `~/.ssh/authorized_keys` di server tujuan; kunci privat selalu tersimpan terenkripsi di Vault.",
                ]),
                new("Port Forwarding (Local, Remote & Dynamic SOCKS5)", [
                    "Buat aturan Local (`-L`, mis. meneruskan port DB/Web internal ke localhost), Remote (`-R`), atau Dynamic SOCKS5 (`-D`, proxy terowongan untuk browser / API Client).",
                    "Dilengkapi fitur Auto-Reconnect eksponensial apabila koneksi jaringan sempat terputus sesaat.",
                ]),
            ]),

        new(
            "team", "9. Sinkronisasi Cloud & Team", G.Team, "#A855F7",
            "Zero-knowledge sync lewat GoCloud/Nextcloud & Google Drive serta kolaborasi Team berbasis peran Ketua, Admin, dan Anggota.",
            [
                new("Sinkronisasi Cloud (Zero-Knowledge)", [
                    "Hubungkan GoCloud/Nextcloud (Login Flow v2) dan/atau Google Drive di menu Akun. Hanya berkas Vault yang sudah terenkripsi di PC yang diunggah — penyedia cloud tidak bisa membaca isinya.",
                    "Profil akun Nextcloud otomatis menampilkan Nama Lengkap (Fullname) atau Email Anda.",
                ]),
                new("Kolaborasi Team: Ketua, Admin & Anggota", [
                    "Ketua Tim (Pembuat Team): memiliki kendali penuh — mengelola aset bersama (Hosts, SSH Keys, Snippets, Forwarding, Database, Koleksi API), mengundang anggota lewat kode sekali pakai, meninjau usulan anggota, menetapkan peran **Admin**, mengeluarkan anggota (dengan rotasi kunci Epoch otomatis), dan membubarkan tim.",
                    "Admin (Ditetapkan oleh Ketua Tim): memiliki kewenangan pengelolaan yang sama dengan Ketua Tim (kelola aset, undang anggota, review usulan, keluarkan Anggota biasa), **kecuali tidak dapat menghapus Ketua Tim, tidak dapat menghapus Admin lain, dan tidak dapat menghapus/membubarkan Tim**.",
                    "Anggota: menerima aset team secara baca-saja (atau mengisi kredensial lokal sendiri untuk item bertanda \"Tanpa rahasia\"), dan dapat mengusulkan aset pribadi ke team.",
                ], Tip: "Fingerprint server (Known Hosts) sengaja TIDAK pernah dibagikan antar anggota tim agar setiap perangkat tetap memverifikasi keaslian server secara mandiri."),
            ]),

        new(
            "security", "10. Keamanan & Audit Log", G.Shield, "#0EA5E9",
            "Perlindungan data tingkat enterprise, Known Hosts, Auto-Lock, Mode Anti-Intip, dan Audit Log tahan-ubah.",
            [
                new("Lapisan Keamanan GoShell", [
                    "Enkripsi Vault: Argon2id + XChaCha20-Poly1305 dengan 5 rotasi backup lokal otomatis (`vault.goshell.bak1..5`).",
                    "Auto-Lock & Anti-Intip: atur kunci otomatis saat idle N menit, kunci otomatis saat layar Windows dikunci (`Win+L`), serta Mode Anti-Intip (`WDA_EXCLUDEFROMCAPTURE`) yang melindungi jendela GoShell dari tangkapan layar / screen-sharing.",
                    "CopySecret: penyalinan password/rahasia dikecualikan dari Clipboard History Windows (`Win+V`) dan dibersihkan otomatis dari clipboard.",
                    "Known Hosts: setiap server baru wajib diverifikasi fingerprint-nya; perubahan kunci host (indikasi MITM) langsung diblokir.",
                ]),
                new("Audit Log Terenkripsi", [
                    "Menu Audit mencatat seluruh aktivitas lokal (login SSH, SFTP, Database, perubahan Vault, Team) dalam rantai hash terenkripsi yang mendeteksi jika ada baris diubah atau dihapus.",
                    "Ekspor laporan ke CSV kapan saja. Jika terjadi ketidakcocokan kunci lama, banner peringatan dapat ditutup atau direset lewat tombol \"Hapus & Reset Log\".",
                ]),
            ]),

        new(
            "shortcuts", "11. Pintasan Keyboard", G.Apps, "#6366F1",
            "Daftar pintasan keyboard untuk navigasi cepat di seluruh aplikasi GoShell.",
            [
                new("Pintasan Utama GoShell", [
                    "Ctrl + N  —  Tambah Host baru (di halaman Hosts)",
                    "Ctrl + Shift + L  —  Kunci Vault segera",
                    "Ctrl + Shift + B  —  Ciutkan / lebarkan menu Sidebar kiri",
                    "Ctrl + Shift + 0  —  Kembali ke halaman Home / Daftar Host",
                    "Ctrl + Shift + 1..9  —  Pindah cepat ke tab terminal 1 s.d. 9",
                    "Ctrl + Tab / Ctrl + Shift + Tab  —  Pindah ke tab terminal berikutnya / sebelumnya",
                    "Ctrl + Shift + W  —  Tutup tab terminal aktif",
                    "Ctrl + Shift + I  —  Buka / tutup panel Info Server live",
                    "Ctrl + Shift + K  —  Buka / tutup panel cepat Kamus CLI & Shortcut",
                    "Ctrl + Shift + F  —  Cari teks di layar terminal (Enter / Shift+Enter untuk berikutnya / sebelumnya)",
                    "Ctrl + klik tautan  —  Buka URL dari output terminal di browser",
                    "Ctrl + Enter  —  Jalankan kueri SQL (atau blok teks terpilih) di halaman Database",
                    "Ctrl + S  —  Simpan berkas di Editor SFTP / simpan perubahan inline staging di Database",
                    "Ctrl + Alt + S  —  Sembunyikan / tampilkan pohon tabel di halaman Database",
                ]),
            ]),
    ];

    public static async Task Show()
    {
        var selectedId = Chapters[0].Id;
        var query = "";

        var navList = Ui.Col(3);
        var contentHost = new ScrollViewer { VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Padding = new Thickness(4, 0, 12, 16) };

        void RenderContent()
        {
            var q = query.Trim();
            var col = Ui.Col(14);
            IEnumerable<HelpChapter> shown = q.Length > 0
                ? Chapters.Where(c =>
                    c.Title.Contains(q, StringComparison.OrdinalIgnoreCase)
                    || c.Summary.Contains(q, StringComparison.OrdinalIgnoreCase)
                    || c.Blocks.Any(b => b.Heading.Contains(q, StringComparison.OrdinalIgnoreCase)
                        || b.Points.Any(p => p.Contains(q, StringComparison.OrdinalIgnoreCase))
                        || (b.Tip?.Contains(q, StringComparison.OrdinalIgnoreCase) ?? false)))
                : Chapters.Where(c => c.Id == selectedId);

            var list = shown.ToList();
            if (list.Count == 0)
            {
                col.Children.Add(Ui.Secondary($"Tidak ditemukan panduan yang cocok dengan “{query}”.", 13, true).With(t => t.Margin = new Thickness(0, 32, 0, 0)));
            }
            else
            {
                foreach (var ch in list)
                {
                    var head = Ui.Row(10,
                        Ui.TintIcon(ch.Glyph, ch.Tint, 34, 15, 9),
                        Ui.Col(2,
                            Ui.Text(ch.Title, 17, FontWeights.Bold),
                            Ui.Secondary(ch.Summary, 12.5, true)));
                    col.Children.Add(head);

                    foreach (var blk in ch.Blocks)
                    {
                        var cardCol = Ui.Col(7, Ui.Text(blk.Heading, 13.5, FontWeights.SemiBold, Theme.AccentBrush));
                        foreach (var pt in blk.Points)
                        {
                            cardCol.Children.Add(Ui.Columns("Auto,*", 8,
                                Ui.Text("•", 12.5, FontWeights.Bold, Theme.Brush(ch.Tint)),
                                Ui.Text(pt, 12.5, fg: Theme.Text, wrap: true)));
                        }
                        if (!string.IsNullOrEmpty(blk.Tip))
                        {
                            cardCol.Children.Add(new Border
                            {
                                Background = Theme.Brush(Theme.Accent, 0.1),
                                BorderBrush = Theme.Brush(Theme.Accent, 0.35),
                                BorderThickness = new Thickness(1),
                                CornerRadius = new CornerRadius(8),
                                Padding = new Thickness(10, 7, 10, 8),
                                Child = Ui.Columns("Auto,*", 8, Ui.Icon(G.Sparkle, 12, Theme.AccentBrush), Ui.Text("Tip: " + blk.Tip, 12, fg: Theme.Text, wrap: true)),
                            });
                        }
                        if (!string.IsNullOrEmpty(blk.Warning))
                        {
                            cardCol.Children.Add(new Border
                            {
                                Background = Theme.Brush(Theme.Orange, 0.12),
                                BorderBrush = Theme.Brush(Theme.Orange, 0.4),
                                BorderThickness = new Thickness(1),
                                CornerRadius = new CornerRadius(8),
                                Padding = new Thickness(10, 7, 10, 8),
                                Child = Ui.Columns("Auto,*", 8, Ui.Icon(G.Warning, 12, Theme.Brush(Theme.Orange)), Ui.Text("Perhatian: " + blk.Warning, 12, fg: Theme.Text, wrap: true)),
                            });
                        }
                        col.Children.Add(Ui.Card(cardCol, 14, 10));
                    }
                }
            }
            contentHost.Content = col;
            contentHost.ChangeView(null, 0, null, true);
        }

        void RenderNav()
        {
            navList.Children.Clear();
            foreach (var ch in Chapters)
            {
                var id = ch.Id;
                bool active = query.Trim().Length == 0 && selectedId == id;
                var b = Ui.Plain(
                    Ui.Row(8,
                        Ui.TintIcon(ch.Glyph, ch.Tint, 22, 11, 6),
                        Ui.Text(ch.Title, 12, active ? FontWeights.SemiBold : FontWeights.Normal, active ? Theme.Text : Theme.Text2)
                            .With(t => t.TextTrimming = TextTrimming.CharacterEllipsis)),
                    () => { selectedId = id; query = ""; RenderNav(); RenderContent(); },
                    new Thickness(8, 6, 8, 6));
                b.HorizontalAlignment = HorizontalAlignment.Stretch;
                b.Background = active ? Theme.Brush(Theme.Accent, 0.14) : new SolidColorBrush(Colors.Transparent);
                b.CornerRadius = new CornerRadius(8);
                navList.Children.Add(b);
            }
        }

        var search = new TextBox { PlaceholderText = "Cari topik panduan (mis. sudo, vpn, team, db)…" };
        search.TextChanged += (_, _) => { query = search.Text; RenderNav(); RenderContent(); };

        RenderNav();
        RenderContent();

        var leftPane = new Border
        {
            Background = Theme.Panel,
            BorderBrush = Theme.Ink(0.08),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(10),
            Padding = new Thickness(8),
            Child = Ui.Rows("Auto,*", 8, search, new ScrollViewer { Content = navList, VerticalScrollBarVisibility = ScrollBarVisibility.Auto }),
        };

        var layout = Ui.Columns("240,*", 14, leftPane, contentHost);
        layout.Width = 860;
        layout.Height = 560;

        var d = Ui.Dialog($"Panduan Penggunaan GoShell v{Config.Version}", layout, null, "Tutup");
        d.Resources["ContentDialogMaxWidth"] = 940.0;
        await d.ShowAsync();
    }
}
