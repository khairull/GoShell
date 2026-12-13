<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Download, RefreshCw, ShieldCheck } from '@lucide/svelte';
  import { errorText, bytes } from '../lib/types';
  import { isMac } from '../lib/platform';

  const pkg = isMac ? '.app.tar.gz' : '.deb';

  let {
    onerror,
    confirm,
  }: {
    onerror: (s: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let url = $state('');
  let publicKey = $state('');
  let autoHours = $state(0);
  let builtin = $state(false);
  let manual = $state(false);
  let installed = $state(false);
  let manualCommand = $state('');
  let busy = $state(false);
  let message = $state('');
  let status = $state<any>({ state: 'idle' });
  let releaseKey = $state('');
  let baseUrl = $state('');
  let timer: ReturnType<typeof setInterval>;

  async function load() {
    try {
      const s = await invoke<any>('update_settings');
      url = s.url;
      publicKey = s.publicKey;
      autoHours = s.autoHours;
      builtin = s.builtin;
      manual = s.manual;
      await poll();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function poll() {
    try {
      status = await invoke('update_status');
    } catch {}
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      await invoke('update_configure', { urlValue: url, publicKey, autoHours: Number(autoHours) });
      message = 'Kepercayaan sumber rilis disimpan.';
      manual = true;
      await poll();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function useBuiltin() {
    busy = true;
    try {
      await invoke('update_use_builtin');
      await load();
      message = 'Sumber rilis bawaan GoShell dipakai kembali.';
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function check() {
    busy = true;
    try {
      const r = await invoke<any>('update_check', { automatic: false });
      message = r.available
        ? 'Versi baru tersedia.'
        : r.configured === false
          ? 'Isi alamat rilis dan kunci publik terlebih dahulu.'
          : 'Aplikasi sudah menggunakan versi terbaru pada sumber ini.';
      await poll();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function download() {
    busy = true;
    try {
      await invoke('update_download', { id: status.id });
      await poll();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function install() {
    if (
      !(await confirm(
        'Pasang pembaruan GoShell?',
        isMac
          ? 'Tutup semua sesi dan transfer dahulu. GoShell.app yang sudah diverifikasi (tanda tangan Ed25519 dan SHA-256) menggantikan aplikasi yang sedang terpasang. Bila folder aplikasi tidak bisa ditulis, folder paket dibuka untuk dipasang manual.'
          : 'Tutup semua sesi dan transfer dahulu. Paket .deb yang sudah diverifikasi (tanda tangan Ed25519 dan SHA-256) dipasang lewat apt-get; sistem akan meminta password administrator. Bila aplikasi tidak terpasang dari .deb, folder paket dibuka untuk dipasang manual.'
      ))
    )
      return;
    try {
      const r = await invoke<any>('update_install', { id: status.id });
      installed = r.installed;
      manualCommand = r.installed ? '' : r.command || '';
      message = r.installed
        ? 'Pembaruan terpasang. Mulai ulang GoShell untuk memakai versi baru.'
        : r.reason === 'tanpa-polkit'
          ? 'Sistem ini tidak menyediakan dialog otorisasi administrator (polkit), misalnya WSL. Pasang paket terverifikasi lewat terminal dengan perintah di bawah, lalu mulai ulang GoShell.'
          : r.reason === 'tanpa-izin-tulis'
            ? 'Folder aplikasi tidak dapat ditulis akun ini. Folder paket terverifikasi telah dibuka; ekstrak GoShell.app ke /Applications (mis. dengan perintah di bawah), lalu mulai ulang GoShell.'
            : r.reason === 'bukan-app'
              ? 'GoShell tidak berjalan dari GoShell.app. Folder paket terverifikasi telah dibuka; pasang manual dengan perintah di bawah.'
              : 'Aplikasi tidak berjalan dari paket .deb. Folder paket terverifikasi telah dibuka; pasang manual dengan perintah di bawah.';
      await poll();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function copyCommand() {
    try {
      await invoke('clipboard_write', { text: manualCommand });
      message = 'Perintah pemasangan disalin.';
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function restart() {
    if (!(await confirm('Mulai ulang GoShell?', 'Vault akan terkunci dan aplikasi dibuka kembali dengan versi baru.'))) return;
    await invoke('update_restart');
  }

  async function exportConfig() {
    try {
      if (
        await invoke('release_config_export', {
          config: {
            releasePrivateKeyPath: releaseKey.trim(),
            artifactBaseUrl: baseUrl.trim(),
          },
        })
      ) {
        message = `Konfigurasi build rilis ${isMac ? 'macOS' : 'Linux'} diekspor.`;
      }
    } catch (e) {
      onerror(errorText(e));
    }
  }

  // Menu macOS "Periksa Pembaruan…" (App.svelte → menuAction)
  const onMenuCheck = () => {
    if (!busy) void check();
  };

  onMount(() => {
    void load();
    timer = setInterval(poll, 750);
    window.addEventListener('goshell:update-check', onMenuCheck);
  });
  onDestroy(() => {
    clearInterval(timer);
    window.removeEventListener('goshell:update-check', onMenuCheck);
  });
</script>

<section class="panel settings-card">
  <div class="section-heading"><h3><ShieldCheck size={17} />Pembaruan aplikasi ({pkg})</h3></div>
  <form class="form-body" onsubmit={save}>
    {#if builtin}
      <p class="field-hint">
        {#if manual}
          Memakai sumber rilis yang Anda atur sendiri.
          <button class="button secondary small" type="button" disabled={busy} onclick={useBuiltin}>Pakai sumber bawaan GoShell</button>
        {:else}
          Memakai sumber rilis bawaan GoShell; pembaruan diperiksa otomatis tiap 6 jam. Mengubah isian di bawah lalu menyimpannya akan mengganti sumber ini.
        {/if}
      </p>
    {/if}
    <label>Alamat manifest rilis HTTPS<input type="url" bind:value={url} placeholder="https://releases.example.org/stable.json" /></label>
    <label>Kunci publik updater (Ed25519)<textarea rows="2" bind:value={publicKey} placeholder="ssh-ed25519 AAAA…"></textarea></label>
    <label>
      Pemeriksaan otomatis
      <select bind:value={autoHours}>
        <option value={0}>Nonaktif</option>
        <option value={6}>Setiap 6 jam</option>
        <option value={24}>Setiap hari</option>
        <option value={168}>Setiap minggu</option>
      </select>
    </label>
    <p class="field-hint">
      Manifest diverifikasi menggunakan tanda tangan Ed25519 dan paket <code>{pkg}</code> diperiksa struktur arsip serta SHA-256 sebelum disediakan.
    </p>
    <div class="row-actions">
      <button class="button secondary small" disabled={busy || status.state === 'downloading'}>Simpan sumber rilis</button>
      <button class="button secondary small" type="button" disabled={busy} onclick={check}><RefreshCw size={14} />Periksa sekarang</button>
    </div>
  </form>
  {#if status.state !== 'idle'}
    <div class="form-body">
      <strong>Versi {status.version}</strong>
      <p class="release-notes">{status.notes}</p>
      {#if status.state === 'downloading'}
        <progress max={status.total || 1} value={status.done}></progress>
        <p>{bytes(status.done || 0)} / {bytes(status.total || 0)}</p>
        <button class="button secondary small" onclick={() => invoke('update_cancel')}>Batalkan unduhan</button>
      {:else if status.state === 'ready'}
        <span class="badge success">Tanda tangan Ed25519 dan SHA-256 paket {pkg} terverifikasi</span>
        <button class="button primary" onclick={install}>Pasang pembaruan</button>
      {:else if status.state === 'installed' || installed}
        <span class="badge success">Versi {status.version} terpasang</span>
        <button class="button primary" onclick={restart}>Mulai ulang sekarang</button>
      {:else}
        <button class="button secondary small" disabled={busy} onclick={download}><Download size={14} />Unduh paket {pkg} terverifikasi</button>
      {/if}
      {#if status.error}<div class="inline-error">{status.error}</div>{/if}
    </div>
  {/if}
  {#if message}<p class="settings-about">{message}</p>{/if}
  {#if manualCommand}
    <div class="row-actions">
      <code class="manual-command">{manualCommand}</code>
      <button class="button secondary small" type="button" onclick={copyCommand}>Salin perintah</button>
    </div>
  {/if}
  <details class="form-body">
    <summary>Konfigurasi penerbit / build rilis {isMac ? 'macOS' : 'Linux'}</summary>
    <p class="field-hint">
      Diisi pada mesin pengembang. Kunci privat Ed25519 tetap berada pada lokasi milik penerbit; aplikasi hanya mengekspor konfigurasi lokasi tanpa menyalin kunci.
    </p>
    <label>Lokasi kunci privat Ed25519 updater<input bind:value={releaseKey} placeholder="/home/developer/goshell-release-key" /></label>
    <label>Alamat dasar berkas rilis<input bind:value={baseUrl} type="url" placeholder="https://releases.example.org/" /></label>
    <button class="button secondary small" onclick={exportConfig}>Ekspor konfigurasi rilis</button>
  </details>
</section>
