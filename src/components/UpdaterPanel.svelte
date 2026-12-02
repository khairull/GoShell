<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Download, RefreshCw, ShieldCheck } from '@lucide/svelte';
  import { errorText, bytes } from '../lib/types';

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
      await poll();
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
        'Buka paket .deb terverifikasi?',
        'Tutup semua sesi dan transfer dahulu. Folder paket .deb yang telah diverifikasi tanda tangan Ed25519 dan SHA-256 akan dibuka untuk dipasang melalui apt/dpkg.'
      ))
    )
      return;
    try {
      await invoke('update_install', { id: status.id });
      message = 'Folder paket .deb terverifikasi telah dibuka.';
    } catch (e) {
      onerror(errorText(e));
    }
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
        message = 'Konfigurasi build rilis Linux diekspor.';
      }
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    void load();
    timer = setInterval(poll, 750);
  });
  onDestroy(() => clearInterval(timer));
</script>

<section class="panel settings-card">
  <div class="section-heading"><h3><ShieldCheck size={17} />Pembaruan aplikasi (.deb)</h3></div>
  <form class="form-body" onsubmit={save}>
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
      Manifest diverifikasi menggunakan tanda tangan Ed25519 dan paket <code>.deb</code> diperiksa struktur arsip serta SHA-256 sebelum disediakan.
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
        <span class="badge success">Tanda tangan Ed25519 dan SHA-256 paket .deb terverifikasi</span>
        <button class="button primary" onclick={install}>Buka paket .deb terverifikasi</button>
      {:else}
        <button class="button secondary small" disabled={busy} onclick={download}><Download size={14} />Unduh paket .deb terverifikasi</button>
      {/if}
      {#if status.error}<div class="inline-error">{status.error}</div>{/if}
    </div>
  {/if}
  {#if message}<p class="settings-about">{message}</p>{/if}
  <details class="form-body">
    <summary>Konfigurasi penerbit / build rilis Linux</summary>
    <p class="field-hint">
      Diisi pada mesin pengembang. Kunci privat Ed25519 tetap berada pada lokasi milik penerbit; aplikasi hanya mengekspor konfigurasi lokasi tanpa menyalin kunci.
    </p>
    <label>Lokasi kunci privat Ed25519 updater<input bind:value={releaseKey} placeholder="/home/developer/goshell-release-key" /></label>
    <label>Alamat dasar berkas rilis<input bind:value={baseUrl} type="url" placeholder="https://releases.example.org/" /></label>
    <button class="button secondary small" onclick={exportConfig}>Ekspor konfigurasi rilis</button>
  </details>
</section>
