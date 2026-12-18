<script lang="ts">
  // Indikator kekuatan master password (buat vault & ganti master password). Algoritma di Rust
  // (`src-tauri/src/password_strength.rs`, sama dengan PasswordStrength.cs Windows). Hanya petunjuk: aturan wajib
  // tetap minimal 10 karakter dan tidak diblokir di sini.
  import { invoke, isTauri } from '@tauri-apps/api/core';

  let { password }: { password: string } = $props();

  interface Strength {
    score: number;
    bits: number;
    label: string;
    hints: string[];
  }

  let result = $state<Strength | null>(null);
  let seq = 0;

  $effect(() => {
    const pw = password;
    const mine = ++seq;
    if (!pw || !isTauri()) {
      result = null;
      return;
    }
    invoke<Strength>('password_strength', { password: pw })
      .then(r => {
        if (mine === seq) result = r;
      })
      .catch(() => {
        if (mine === seq) result = null;
      });
  });

  const tone = $derived(!result ? '' : result.score <= 1 ? 'weak' : result.score === 2 ? 'fair' : 'strong');
</script>

{#if result && password}
  <div class="strength {tone}" aria-live="polite">
    <div class="strength-row">
      <div class="strength-bar" role="meter" aria-valuemin="0" aria-valuemax="4" aria-valuenow={result.score} aria-label="Kekuatan password">
        <i style:width={`${((result.score === 0 ? 0.4 : result.score) / 4) * 100}%`}></i>
      </div>
      <span class="strength-label">{result.label}</span>
    </div>
    {#if result.hints.length}<p class="strength-hint">{result.hints[0]}</p>{/if}
  </div>
{/if}

<style>
  .strength {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: -6px;
    --tone: var(--accent);
  }
  .strength.weak {
    --tone: var(--red);
  }
  .strength.fair {
    --tone: var(--amber);
  }
  .strength-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .strength-bar {
    flex: 1;
    height: 4px;
    border-radius: 2px;
    background: var(--hover);
    overflow: hidden;
  }
  .strength-bar i {
    display: block;
    height: 100%;
    background: var(--tone);
    border-radius: 2px;
    transition: width 0.15s;
  }
  .strength-label {
    font-size: 11px;
    font-weight: 550;
    color: var(--tone);
    white-space: nowrap;
  }
  .strength-hint {
    font-size: 11px;
    line-height: 1.6;
    color: var(--muted);
    margin: 0;
  }
</style>
