<script lang="ts">
  import GoogleDrivePanel from './GoogleDrivePanel.svelte';
  import PasswordField from './PasswordField.svelte';
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Cloud, RefreshCw, LogOut, ShieldCheck, ExternalLink, X } from '@lucide/svelte';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';
  import { syncTeamsManual } from '../lib/teamSync';

  let {
    onerror,
    onchange,
    confirm,
  }: {
    onerror: (s: string) => void;
    onchange: () => Promise<void>;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let account = $state<{
    connected: boolean;
    server?: string;
    login?: string;
    displayName?: string;
    email?: string;
  }>({ connected: false });
  let server = $state('');
  let busy = $state(false);
  let polling = $state(false);
  let message = $state('');
  let restore = $state(false);
  let password = $state('');
  let timer: ReturnType<typeof setInterval> | undefined;
  let destroyed = false;

  async function refresh() {
    try {
      const s = await invoke<any>('cloud_status');
      account = { ...s, connected: !!s.nextcloudConnected };
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function connect(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    message = '';
    try {
      await invoke<{ server: string; loginUrl: string }>('cloud_login', { server: server.trim() });
      polling = true;
      message = 'Browser telah dibuka. Selesaikan login & klik "Grant access", lalu kembali ke GoShell…';
      clearInterval(timer);
      timer = setInterval(() => void poll(), 2500);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  function cancelLogin() {
    clearInterval(timer);
    polling = false;
    message = 'Login GoCloud dibatalkan.';
  }

  let inPoll = false;
  async function poll() {
    if (inPoll || destroyed) return;
    inPoll = true;
    try {
      const res = await invoke<{ status: string; login?: string; displayName?: string }>('cloud_poll');
      if (res.status === 'connected') {
        clearInterval(timer);
        polling = false;
        message = 'Akun GoCloud terhubung. Sinkronkan atau pulihkan vault yang sudah ada.';
        await refresh();
      } else if (res.status === 'idle') {
        clearInterval(timer);
        polling = false;
      }
    } catch (e) {
      clearInterval(timer);
      polling = false;
      onerror(errorText(e));
    } finally {
      inPoll = false;
    }
  }

  async function sync() {
    busy = true;
    try {
      await invoke('cloud_sync');
      const teamError = await syncTeamsManual();
      await onchange();
      message = `Sinkronisasi selesai · ${new Date().toLocaleTimeString('id-ID')}`;
      if (teamError) onerror(`Cloud tersinkron, tetapi sinkron team gagal: ${errorText(teamError)}`);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function adopt(e: SubmitEvent) {
    e.preventDefault();
    if (
      !(await confirm(
        'Pulihkan vault dari cloud?',
        'Gunakan master password vault di cloud. Data lokal akan digabung; tutup sesi dan transfer terlebih dahulu.'
      ))
    )
      return;
    busy = true;
    try {
      await invoke('cloud_adopt', { password });
      window.dispatchEvent(new Event('goshell:hello-changed'));
      await onchange();
      restore = false;
      message = 'Vault cloud berhasil dipulihkan.';
    } catch (e) {
      onerror(errorText(e));
    } finally {
      password = '';
      busy = false;
    }
  }

  async function disconnect() {
    if (
      !(await confirm(
        'Lepaskan akun cloud?',
        'Kredensial di perangkat ini dihapus. Salinan vault di cloud tetap tersedia.'
      ))
    )
      return;
    try {
      await invoke('cloud_disconnect');
      await refresh();
      message = 'Akun dilepas dari perangkat ini.';
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    void refresh();
  });
  onDestroy(() => {
    destroyed = true;
    clearInterval(timer);
    password = '';
  });
</script>

<div class="page-heading">
  <div>
    <h1>Akun</h1>
    <p>GoCloud / Nextcloud dan sinkronisasi vault terenkripsi.</p>
  </div>
</div>

<section class="panel account-card">
  <div class="large-icon"><Cloud size={30} /></div>
  <h2>{account.connected ? 'Terhubung ke GoCloud' : 'Tanpa akun'}</h2>
  <p class="muted">
    {account.connected
      ? account.displayName || account.email || account.login
      : 'Vault Anda tetap dapat digunakan sepenuhnya secara lokal.'}
  </p>
  {#if account.connected}
    <code>{account.server}</code>
    <div class="row-actions centered">
      <button class="button primary" disabled={busy} onclick={sync}>
        <RefreshCw size={16} />Sinkronkan sekarang
      </button>
      <button class="button secondary" disabled={busy} onclick={() => (restore = !restore)}>
        Pulihkan vault cloud
      </button>
      <button class="button secondary" disabled={busy} onclick={disconnect}>
        <LogOut size={16} />Lepaskan akun
      </button>
    </div>
    {#if restore}
      <form class="cloud-form" onsubmit={adopt}>
        <label>
          Master password vault cloud
          <PasswordField bind:value={password} required autocomplete="current-password" />
        </label>
        <button class="button primary" disabled={busy}>Pulihkan dan gabungkan</button>
      </form>
    {/if}
  {:else}
    <form class="cloud-form" onsubmit={connect}>
      <label>
        Alamat GoCloud / Nextcloud
        <input
          type="url"
          bind:value={server}
          placeholder="https://gocloud.example.org"
          required
          disabled={polling}
        />
      </label>
      <div class="row-actions centered">
        <button class="button primary" disabled={busy || polling}>
          <ExternalLink size={16} />{polling ? 'Menunggu login di browser…' : 'Hubungkan GoCloud'}
        </button>
        {#if polling}
          <button type="button" class="button secondary" onclick={cancelLogin}>
            <X size={15} />Batalkan
          </button>
        {/if}
      </div>
    </form>
  {/if}
  {#if message}<div class="notice">{message}</div>{/if}
</section>

<div class="notice">
  <ShieldCheck size={20} />
  <div>
    <strong>Master password tetap di perangkat</strong>
    <span>
      Hanya vault terenkripsi yang dikirim. Kredensial akun dilindungi melalui {isMac ? 'Keychain macOS' : 'Linux Secret Service (GNOME Keyring / KWallet)'} atau enkripsi XChaCha20-Poly1305 khusus pengguna {isMac ? 'Mac' : 'Linux'} ini. Sinkronkan melalui tombol di atas atau aktifkan interval otomatis pada Pengaturan.
    </span>
  </div>
</div>

<GoogleDrivePanel {onerror} {onchange} {confirm} />
