<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Fingerprint } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import PasswordField from './PasswordField.svelte';
  import { errorText } from '../lib/types';

  let {
    locked = false,
    onunlock = async () => {},
    onerror,
  }: {
    locked?: boolean;
    onunlock?: () => Promise<void>;
    onerror: (message: string) => void;
  } = $props();

  let status = $state({ available: false, enabled: false });
  let busy = $state(false);
  let show = $state(false);
  let password = $state('');
  let error = $state('');

  async function refresh() {
    try {
      status = await invoke('hello_status');
    } catch {
      /* Jika keyring sistem tidak aktif, login master password tetap berfungsi normal. */
    }
  }

  async function unlock() {
    busy = true;
    try {
      await invoke('hello_unlock');
      await onunlock();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function enable(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = '';
    try {
      await invoke('hello_enable', { password });
      show = false;
      await refresh();
    } catch (e) {
      error = errorText(e);
    } finally {
      password = '';
      busy = false;
    }
  }

  async function disable() {
    busy = true;
    try {
      await invoke('hello_disable');
      await refresh();
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void refresh();
    window.addEventListener('goshell:hello-changed', refresh);
    return () => window.removeEventListener('goshell:hello-changed', refresh);
  });
</script>

{#if locked}
  {#if status.enabled}
    <button class="button secondary auth-submit" type="button" onclick={unlock} disabled={busy}>
      <Fingerprint size={18} />{busy ? 'Membuka dari Keyring Sistem…' : 'Buka dengan Keyring Sistem'}
    </button>
  {/if}
{:else}
  <div class="setting-row">
    <div>
      <strong>Keyring Sistem Linux (Secret Service)</strong>
      <p>
        {status.enabled
          ? 'Kunci pembuka vault disimpan terbungkus AES-256-GCM pada layanan keyring desktop.'
          : status.available
            ? 'Buka cepat vault melalui GNOME Keyring / KDE Wallet (secret-tool).'
            : 'Aktifkan daemon GNOME Keyring atau KWallet serta paket libsecret-tools untuk pembuka cepat.'}
        Master password tetap diperlukan untuk pemulihan.
      </p>
    </div>
    <button
      class="button small secondary"
      disabled={busy || (!status.available && !status.enabled)}
      onclick={() => (status.enabled ? disable() : (show = true))}
    >
      <Fingerprint size={15} />{status.enabled ? 'Nonaktifkan' : 'Aktifkan'}
    </button>
  </div>
{/if}

{#if show}
  <Modal
    title="Aktifkan Pembuka Keyring Sistem"
    subtitle="Konfirmasi master password untuk membungkus kunci pembuka pada Secret Service desktop Linux Anda."
    dismissible={!busy}
    onclose={() => {
      show = false;
      password = '';
      error = '';
    }}
  >
    <form onsubmit={enable}>
      <div class="form-body">
        <label>
          Master password
          <PasswordField
            bind:value={password}
            autocomplete="current-password"
            required
            disabled={busy}
            data-initial-focus
          />
        </label>
        <p class="muted">
          Mengganti master password vault akan mencabut pembuka keyring sampai Anda mengaktifkannya kembali.
        </p>
        {#if error}<div class="inline-error" role="alert">{error}</div>{/if}
      </div>
      <div class="modal-footer">
        <button
          type="button"
          class="button secondary"
          disabled={busy}
          onclick={() => {
            show = false;
            password = '';
          }}
        >
          Batal
        </button>
        <button class="button primary" disabled={busy}>
          {busy ? 'Menyimpan ke Keyring…' : 'Simpan ke Keyring'}
        </button>
      </div>
    </form>
  </Modal>
{/if}
