<script lang="ts">
  import { Search, BookOpen, X } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import { isMac, shortcut } from '../lib/platform';

  let { onclose }: { onclose: () => void } = $props();
  let query = $state('');
  let activeId = $state('start');

  /** Nama platform untuk teks panduan. */
  const os = isMac ? 'macOS' : 'Linux';
  /** Pintasan aplikasi: Ctrl di Linux, ⌘ di macOS. Kombinasi tombol yang dikirim ke terminal tidak memakai ini. */
  const k = shortcut;

  const chapters = [
    {
      id: 'start',
      title: '1. Memulai & Vault Terenkripsi',
      body: `GoShell ${os} (id.my.elkhair.goshell) menyimpan seluruh host, SSH key, database, API Client, dan data Team di dalam satu berkas vault terenkripsi Argon2id + XChaCha20-Poly1305 (VAULT_SCHEMA = 3).\n\n• Kompatibel penuh untuk sinkronisasi dengan GoShell Windows, Linux, dan Android.\n• Rotasi cadangan otomatis (.bak1–.bak5) dengan izin berkas ketat POSIX 0600/0700.\n• ${
        isMac
          ? 'Anda dapat mengaktifkan pembuka cepat lewat Keychain macOS (dikonfirmasi Touch ID atau password Mac)'
          : 'Anda dapat mengaktifkan pembuka cepat lewat Keyring Sistem Linux (GNOME Keyring / KWallet)'
      } dan Auto-Lock saat idle di Pengaturan.${isMac ? '\n• Vault otomatis terkunci saat layar Mac dikunci (⌃⌘Q, Mac tidur, ganti pengguna); dapat dimatikan di Pengaturan.' : ''}`,
    },
    {
      id: 'ssh',
      title: '2. Hosts, SSH Murni, Impor Config & VPN',
      body: `• Mesin SSH murni (russh) di Rust — mendukung Password, Ed25519/OpenSSH Keychain, SSH Agent ($SSH_AUTH_SOCK), 2FA OTP, Jump Host, serta Proxy SOCKS5/HTTP.\n• Klik "Impor SSH Config" di halaman Hosts untuk mengimpor otomatis entri dari ~/.ssh/config atau berkas konfigurasi SSH lainnya.\n• Lencana VPN di bagian atas halaman Hosts memantau otomatis interface VPN ${os} aktif (${
        isMac ? 'utun*, ipsec*, ppp*, wg*, tun*' : 'tun*, wg*, ppp*, tailscale*, zt*'
      }).\n• Menu titik tiga pada tiap kartu host menyediakan "Cek update paket" (apt/dnf/zypper/pacman/apk) tanpa memerlukan hak root.`,
    },
    {
      id: 'terminal',
      title: '3. Terminal, SudoGuard, Tema & Clipboard',
      body: `• Mendukung SSH, ${
        isMac
          ? 'Shell Lokal macOS ($SHELL, Zsh, Bash), Telnet, dan Serial macOS (/dev/cu.*, mis. adaptor USB-serial)'
          : 'Shell Lokal Linux ($SHELL, Bash, Zsh), Telnet, dan Serial Linux (/dev/ttyUSB*, /dev/ttyACM*)'
      }.\n• SudoGuard: mendeteksi prompt [sudo] password yang sah dan mengisi otomatis atau meminta konfirmasi bila mendeteksi sesi SSH bersarang.\n• Sorot Otomatis (ccze): mewarnai log error, warning, IP, tanggal, dan kode HTTP pada teks polos (otomatis mati di Nano/Vim/htop).\n• 5 Tema Terminal: Gelap, Terang, Neon, Kontras Tinggi, dan Hacker (CRT Hijau). Gunakan ${
        isMac ? '⌘+ / ⌘− / ⌘0' : 'Ctrl+/Ctrl-/Ctrl+0'
      } untuk zoom ukuran font.\n• ${
        isMac
          ? 'Blok teks di terminal langsung menyalin ke clipboard macOS (pbcopy); ⌘C menyalin, ⌘V atau klik kanan menempel. Ctrl+C tetap dikirim ke server sebagai interupsi.'
          : 'Blok teks di terminal langsung menyalin ke clipboard native Linux (wl-copy / xclip), dan klik kanan langsung menempel.'
      }`,
    },
    {
      id: 'snippets',
      title: '4. Snippets Dinamis, Riwayat & Kamus CLI',
      body: `• Pada bilah atas terminal tersedia 3 panel samping cepat: Snippets (${k('Ctrl+Shift+P')}), Riwayat Sesi (${k('Ctrl+Shift+H')}), dan Kamus CLI (${k('Ctrl+Shift+K')}).\n• Snippets mendukung parameter dinamis berformat {{nama}} atau {{nama=nilai_bawaan}} — saat dijalankan, GoShell akan menampilkan dialog pengisian nilai sebelum dikirim ke terminal.\n• Kamus CLI memuat 90+ referensi terkurasi (Nano, Vim, Bash, Debian/Ubuntu, ${
        isMac ? 'macOS/Homebrew, ' : ''
      }Docker, DB, CSIRT) dan dapat mengirim kombinasi tombol mentah (mis. Ctrl+O atau Esc :wq Enter) langsung ke editor aktif.`,
    },
    {
      id: 'sftp',
      title: '5. SFTP Dua Panel & Editor Teks Langsung',
      body: `• Jelajahi folder lokal ${os} dan server jarak jauh secara berdampingan.\n• Antrean unggah/unduh tersimpan dan dapat dijeda lalu dilanjutkan kembali (resumable).\n• Pilih berkas teks <= 1 MiB di panel server lalu klik "Edit Teks" untuk menyunting langsung dan menyimpan ke server dengan ${k('Ctrl+S')}.`,
    },
    {
      id: 'database',
      title: '6. Database Multi-Tab & Impor URI',
      body: `• Mendukung 8 engine (PostgreSQL, MySQL, MariaDB, SQL Server, SQLite, Redis, MongoDB, ClickHouse) melalui rustls tanpa ketergantungan libssl sistem, termasuk lewat Tunnel SSH.\n• Klik "Impor URI" untuk menempel langsung Connection URI (postgres://, mysql://, redis://, mongodb://) atau baris .env.\n• Workspace multi-tab menampilkan pohon DATABASE (expand ▸/▾) + grup SISTEM terlipat, tab Ringkasan, Jelajah, Struktur, dan SQL.\n• Blok sebagian query SQL lalu tekan ${k('Ctrl+Enter')} untuk menjalankan seleksi saja; Destructive SQL Guard akan meminta konfirmasi ketat untuk DROP/TRUNCATE atau DELETE/UPDATE tanpa WHERE.\n• Klik header kolom untuk mengurutkan (ASC/DESC), filter baris langsung, atau salin sebagai Markdown Table, TSV (Excel), maupun ekspor CSV.`,
    },
    {
      id: 'api',
      title: '7. API Client (REST & GraphQL)',
      body: `• Kirim permintaan HTTP/HTTPS (GET/POST/PUT/PATCH/DELETE/HEAD/OPTIONS) dengan Headers, Auth (Bearer / Basic), serta Body JSON, GraphQL, atau Raw Text.\n• Mendukung variabel Environment {{nama}} dan variabel dinamis {{$guid}}, {{$timestamp}}, {{$isoTimestamp}}, {{$randomInt}}.\n• Impor koleksi Postman v2.1 JSON (dengan pembersihan otomatis path berkas lokal demi keamanan). Seluruh koleksi & environment tersimpan di Vault v3 dan ikut sinkron cloud.`,
    },
    {
      id: 'cloud',
      title: '8. Cloud Sync, Team E2E & Pintasan Keyboard',
      body: `• Sinkronkan vault terenkripsi lewat ${
        isMac ? 'GoCloud / Nextcloud (Login Flow v2). Google Drive belum tersedia di macOS.' : 'GoCloud / Nextcloud (Login Flow v2) dan Google Drive (OAuth PKCE).'
      }\n• Manajemen Team E2E: peran Master/Admin/Member, kode undangan, usulan aset, opsi strip secrets, rotasi epoch kunci, serta penonaktifan otomatis agent/X11 forwarding pada host Team.\n\nPintasan Utama:\n• ${k('Ctrl+K')} : Pencarian cepat host & shell lokal\n• ${k('Ctrl+T')} : Buka shell lokal ${os} baru\n• ${k('Ctrl+W')} : Tutup tab terminal aktif\n• ${k('Ctrl+Shift+S')} : Skrinsut terminal aktif / tampilan ini (+${isMac ? '⌥' : 'Alt'}: seluruh jendela)\n• ${k('Ctrl+Shift+P')} : Panel Snippets di Terminal\n• ${k('Ctrl+Shift+H')} : Panel Riwayat Perintah Sesi\n• ${k('Ctrl+Shift+K')} : Panel Kamus CLI & Shortcut\n• ${isMac ? '⌘F' : 'Ctrl+Shift+F'} : Cari di scrollback terminal\n• ${k('Ctrl+Shift+Enter')} : Mode fokus terminal\n• ${k('Ctrl+Shift+L')} : Kunci vault segera\n• Ctrl+Tab : Pindah ke tab terminal berikutnya\n• ${isMac ? '⌘0–⌘9' : 'Alt+0–Alt+9'} : Pindah halaman${isMac ? ' (di dalam terminal, ⌘0 mereset zoom font)' : ''}${isMac ? '\n• ⌘Q : Keluar dari GoShell (menutup semua sesi)\n• ⌘, : Pengaturan\n\nTombol tutup jendela (merah) hanya menyembunyikan GoShell; sesi SSH, transfer, dan agen tetap berjalan. Klik ikon GoShell di Dock untuk membukanya lagi.' : ''}`,
    },
  ];

  const filtered = $derived(
    chapters.filter(c => {
      if (!query.trim()) return true;
      const q = query.toLowerCase();
      return c.title.toLowerCase().includes(q) || c.body.toLowerCase().includes(q);
    })
  );

  const selected = $derived(filtered.find(c => c.id === activeId) ?? filtered[0] ?? null);
</script>

<Modal title="Bantuan & Panduan GoShell {os}" subtitle="Panduan penggunaan lengkap v0.8.6" wide {onclose}>
  <div class="help-body">
    <div class="search-field">
      <Search size={15} />
      <input bind:value={query} placeholder="Cari topik panduan (mis. sudo, ssh config, database, postman)…" data-initial-focus />
      {#if query}
        <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (query = '')}><X size={14} /></button>
      {/if}
    </div>
    <div class="help-grid">
      <nav class="help-nav">
        {#each filtered as ch (ch.id)}
          <button class:active={selected?.id === ch.id} onclick={() => (activeId = ch.id)}>
            <BookOpen size={13} /><span>{ch.title}</span>
          </button>
        {/each}
      </nav>
      <article class="panel help-content">
        {#if selected}
          <h3>{selected.title}</h3>
          <p>{selected.body}</p>
        {:else}
          <p class="muted">Tidak ada topik panduan yang cocok.</p>
        {/if}
      </article>
    </div>
  </div>
  <div class="modal-footer">
    <button class="button primary" onclick={onclose}>Tutup Panduan</button>
  </div>
</Modal>

<style>
  .help-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 4px 0 8px;
  }
  .help-grid {
    display: grid;
    grid-template-columns: 230px 1fr;
    gap: 12px;
    min-height: 320px;
  }
  .help-nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .help-nav button {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
    text-align: left;
    font-size: 12.5px;
  }
  .help-nav button.active,
  .help-nav button:hover {
    background: rgba(63, 208, 180, 0.14);
    color: var(--text);
    font-weight: 600;
  }
  .help-content {
    padding: 16px;
    overflow-y: auto;
    max-height: 400px;
  }
  .help-content h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }
  .help-content p {
    margin: 0;
    white-space: pre-wrap;
    line-height: 1.65;
    font-size: 13px;
    color: var(--text);
  }
</style>
