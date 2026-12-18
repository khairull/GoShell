<script lang="ts">
  // Kolom master password dengan ikon mata (tampilkan/sembunyikan). Dipakai pada kolom yang kosong saat dibuka
  // (buka/pulihkan/buat/ganti master password), jadi boleh langsung diintip tanpa verifikasi. Saat skrinsut
  // (`shotHiding`), kolom yang sedang terlihat disembunyikan lagi agar password tidak ikut terpotret.
  import { Eye, EyeOff } from '@lucide/svelte';
  import type { HTMLInputAttributes } from 'svelte/elements';
  import { shotHiding } from '../lib/shots';

  let { value = $bindable(''), ...rest }: { value?: string } & Omit<HTMLInputAttributes, 'type' | 'value'> = $props();
  let shown = $state(false);
  const hiding = shotHiding();
</script>

<span class="password-field">
  <input {...rest} type={shown && !$hiding ? 'text' : 'password'} bind:value spellcheck="false" autocapitalize="off" />
  <button
    type="button"
    class="password-eye"
    tabindex="-1"
    disabled={rest.disabled}
    title={shown ? 'Sembunyikan password' : 'Tampilkan password'}
    aria-label={shown ? 'Sembunyikan password' : 'Tampilkan password'}
    aria-pressed={shown}
    onclick={() => (shown = !shown)}
  >
    {#if shown}<EyeOff size={15} />{:else}<Eye size={15} />{/if}
  </button>
</span>

<style>
  .password-field {
    position: relative;
    display: flex;
    flex: 1;
    min-width: 0;
  }
  .password-field input {
    flex: 1;
    min-width: 0;
    padding-right: 38px;
  }
  .password-eye {
    position: absolute;
    right: 4px;
    top: 50%;
    transform: translateY(-50%);
    width: 30px;
    height: 30px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 5px;
    color: var(--muted);
    padding: 0;
  }
  .password-eye:hover:not(:disabled) {
    color: var(--text);
    background: var(--hover);
  }
</style>
