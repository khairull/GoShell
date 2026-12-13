<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Monitor } from '@lucide/svelte';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';

  let { onerror }: { onerror: (s: string) => void } = $props();
  let display = $state(0);
  let cookie = $state('');
  let hasCookie = $state(false);
  let autoDetected = $state(false);
  let busy = $state(false);
  let message = $state('');

  async function load() {
    try {
      const s = await invoke<{ display: number; hasCookie: boolean; autoDetected?: boolean }>('x11_settings');
      display = s.display;
      hasCookie = s.hasCookie;
      autoDetected = !!s.autoDetected;
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      await invoke('x11_save', { display: Number(display), newCookie: cookie || null, clear: false });
      cookie = '';
      await load();
      message = 'Pengaturan X11 tersimpan.';
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function resetAuto() {
    busy = true;
    try {
      await invoke('x11_save', { display: 0, newCookie: null, clear: true });
      cookie = '';
      await load();
      message = 'Kembali menggunakan deteksi otomatis $DISPLAY & xauth.';
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  onMount(() => void load());
</script>

<section class="panel settings-card">
  <div class="section-heading">
    <h3><Monitor size={17} />X11 forwarding ({isMac ? 'XQuartz' : 'Xorg / Xwayland'})</h3>
    {#if autoDetected}
      <span class="badge success">Otomatis via xauth</span>
    {/if}
  </div>
  <form class="form-body" onsubmit={save}>
    <p class="field-hint">
      {#if isMac}
        Pasang dan jalankan XQuartz (xquartz.org). GoShell mendeteksi otomatis
        display dan cookie <code>xauth</code> XQuartz (<code>/opt/X11/bin/xauth</code>).
      {:else}
        Di Debian/Ubuntu, GoShell mendeteksi otomatis <code>$DISPLAY</code> dan cookie <code>xauth</code> sesi desktop Anda.
      {/if}
      Isi kolom di bawah hanya bila ingin menimpa secara manual.
    </p>
    <label>
      Nomor display lokal
      <input type="number" min="0" max="63" bind:value={display} required />
    </label>
    <label>
      Cookie MIT-MAGIC-COOKIE-1 <span class="optional">opsional</span>
      <input
        type="password"
        bind:value={cookie}
        placeholder={autoDetected
          ? 'Terdeteksi otomatis dari xauth · isi untuk menimpa'
          : hasCookie
            ? 'Tersimpan · kosong untuk mempertahankan'
            : '32 digit heksadesimal'}
        autocomplete="off"
        pattern={'[0-9a-fA-F]{32}'}
      />
    </label>
    <p class="field-hint">
      Cookie asli tidak pernah dikirim ke server SSH (GoShell membuat cookie sekali-pakai dan memvalidasi di sisi lokal).
    </p>
    {#if message}<p class="muted">{message}</p>{/if}
    <div class="row-actions">
      <button class="button secondary small" disabled={busy}>Simpan X11</button>
      {#if hasCookie && !autoDetected}
        <button type="button" class="button secondary small" disabled={busy} onclick={resetAuto}>
          Gunakan deteksi otomatis
        </button>
      {/if}
    </div>
  </form>
</section>
