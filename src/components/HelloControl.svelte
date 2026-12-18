<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Fingerprint } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import PasswordField from './PasswordField.svelte';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';

  /** Teks khusus platform: Keychain + Touch ID di macOS, Secret Service di Linux. */
  const T = isMac
    ? {
        unlock: 'Buka dengan Touch ID',
        unlocking: 'Menunggu Touch ID…',
        heading: 'Keychain macOS + Touch ID',
        enabled: 'Kunci pembuka vault disimpan terbungkus AES-256-GCM di Keychain macOS; tiap pembukaan dikonfirmasi Touch ID atau password Mac.',
        available: 'Buka cepat vault lewat Keychain macOS, dikonfirmasi Touch ID atau password Mac.',
        unavailable: 'Keychain macOS atau konfirmasi Touch ID/password Mac tidak dapat dipakai pada sesi ini.',
        modalTitle: 'Aktifkan Pembuka Touch ID',
        modalSubtitle: 'Konfirmasi master password untuk membungkus kunci pembuka di Keychain macOS.',
      }
    : {
        unlock: 'Buka dengan Keyring Sistem',
        unlocking: 'Membuka dari Keyring Sistem…',
        heading: 'Keyring Sistem Linux (Secret Service)',
        enabled: 'Kunci pembuka vault disimpan terbungkus AES-256-GCM pada layanan keyring desktop.',
        available: 'Buka cepat vault melalui GNOME Keyring / KDE Wallet (secret-tool).',
        unavailable: 'Aktifkan daemon GNOME Keyring atau KWallet serta paket libsecret-tools untuk pembuka cepat.',
        modalTitle: 'Aktifkan Pembuka Keyring Sistem',
        modalSubtitle: 'Konfirmasi master password untuk membungkus kunci pembuka pada Secret Service desktop Linux Anda.',
      };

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
      <Fingerprint size={18} />{busy ? T.unlocking : T.unlock}
    </button>
  {/if}
{:else}
  <div class="setting-row">
    <div>
      <strong>{T.heading}</strong>
      <p>
        {status.enabled
          ? T.enabled
          : status.available
            ? T.available
            : T.unavailable}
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
    title={T.modalTitle}
    subtitle={T.modalSubtitle}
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
          {busy ? (isMac ? 'Menyimpan ke Keychain…' : 'Menyimpan ke Keyring…') : isMac ? 'Simpan ke Keychain' : 'Simpan ke Keyring'}
        </button>
      </div>
    </form>
  </Modal>
{/if}
