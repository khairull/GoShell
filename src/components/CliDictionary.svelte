<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    BookOpen,
    Copy,
    CornerDownLeft,
    Keyboard,
    Plus,
    Search,
    Send,
    ShieldAlert,
    Star,
    Trash2,
    X,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import type { CliCategory, CliEntry } from '../lib/types';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';

  let {
    compact = false,
    hasActiveTerminal = false,
    onclose,
    onsendraw,
    onpaste,
    onerror,
    onsuccess,
    confirm,
  }: {
    compact?: boolean;
    hasActiveTerminal?: boolean;
    onclose?: () => void;
    onsendraw: (sequence: string) => void;
    onpaste: (text: string, execute: boolean) => void;
    onerror: (msg: string) => void;
    onsuccess: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let categories = $state<CliCategory[]>([]);
  let entries = $state<CliEntry[]>([]);
  let favorites = $state<string[]>([]);
  let activeCat = $state('all');
  let query = $state('');
  let createOpen = $state(false);
  let draftCode = $state('');
  let draftTitle = $state('');
  let draftDesc = $state('');
  let draftCat = $state('Kustom');
  let draftShortcut = $state(false);
  let draftCaution = $state(false);
  let keyPreview = $state('');
  let busy = $state(false);

  async function load() {
    try {
      const res = await invoke<{
        categories: CliCategory[];
        favorites: string[];
        entries: CliEntry[];
      }>('cli_dict_list');
      categories = res.categories;
      favorites = res.favorites;
      entries = res.entries;
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    void load();
  });

  const filtered = $derived(
    entries.filter(item => {
      if (activeCat === 'fav' && !favorites.includes(item.id)) return false;
      if (activeCat !== 'all' && activeCat !== 'fav' && item.category !== activeCat) return false;
      if (!query.trim()) return true;
      const q = query.toLowerCase();
      return (
        item.code.toLowerCase().includes(q) ||
        item.title.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q)
      );
    })
  );

  async function toggleFav(id: string) {
    try {
      favorites = await invoke<string[]>('cli_dict_toggle_fav', { id });
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function updateKeyPreview() {
    if (!draftShortcut || !draftCode.trim()) {
      keyPreview = '';
      return;
    }
    try {
      const parsed = await invoke<string>('cli_dict_parse_keys', { text: draftCode });
      keyPreview = `Valid (${parsed.length} byte terminal)`;
    } catch (e) {
      keyPreview = `Format belum valid: ${errorText(e)}`;
    }
  }

  async function saveCustom(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      await invoke('cli_dict_add_custom', {
        entry: {
          id: '',
          category: draftCat || 'Kustom',
          code: draftCode.trim(),
          title: draftTitle.trim(),
          description: draftDesc.trim(),
          isShortcut: draftShortcut,
          keystrokeSequence: null,
          isCaution: draftCaution,
          isCustom: true,
        },
      });
      createOpen = false;
      draftCode = '';
      draftTitle = '';
      draftDesc = '';
      await load();
      onsuccess('Entri kamus kustom ditambahkan.');
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function removeCustom(item: CliEntry) {
    if (!(await confirm('Hapus entri kamus kustom?', item.title))) return;
    try {
      await invoke('cli_dict_remove_custom', { id: item.id });
      await load();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function triggerShortcut(item: CliEntry) {
    if (!hasActiveTerminal) {
      onerror('Buka dan sambungkan tab terminal terlebih dahulu.');
      return;
    }
    if (
      item.isCaution &&
      !(await confirm('Kirim shortcut berisiko?', `${item.code} — ${item.title}`))
    ) {
      return;
    }
    if (item.keystrokeSequence) {
      onsendraw(item.keystrokeSequence);
    } else {
      try {
        const seq = await invoke<string>('cli_dict_parse_keys', { text: item.code });
        onsendraw(seq);
      } catch (e) {
        onerror(errorText(e));
      }
    }
  }

  async function triggerCommand(item: CliEntry, execute: boolean) {
    if (!hasActiveTerminal) {
      onerror('Buka dan sambungkan tab terminal terlebih dahulu.');
      return;
    }
    if (
      execute &&
      item.isCaution &&
      !(await confirm('Jalankan perintah langsung di server?', `${item.code}\n\n${item.description}`))
    ) {
      return;
    }
    onpaste(item.code, execute);
  }
</script>

<section class="cli-dict-wrap" class:compact>
  {#if compact}
    <div class="cli-compact-header">
      <div>
        <strong><BookOpen size={15} /> Kamus CLI & Shortcut</strong>
        <small>Kirim langsung ke Nano, Vim, atau Bash aktif</small>
      </div>
      <div class="row-actions">
        <button class="icon-button" title="Tambah entri kustom" onclick={() => (createOpen = true)}>
          <Plus size={15} />
        </button>
        {#if onclose}
          <button class="icon-button" aria-label="Tutup panel Kamus CLI" onclick={onclose}>
            <X size={15} />
          </button>
        {/if}
      </div>
    </div>
  {:else}
    <div class="page-heading">
      <div>
        <div class="eyebrow">REFERENSI INTERAKTIF ADMIN & CSIRT</div>
        <h1>Kamus CLI & Shortcut</h1>
        <p>
          {entries.length} referensi terkurasi (Nano, Vim, Bash, Debian/Ubuntu, {isMac ? 'macOS/Homebrew, ' : ''}Docker, DB, dan CSIRT).
          Kirim kombinasi tombol langsung ke editor aktif atau tempel ke terminal.
        </p>
      </div>
      <button class="button primary" onclick={() => (createOpen = true)}>
        <Plus size={16} /> Tambah Kustom
      </button>
    </div>
  {/if}

  <div class="cli-search-bar">
    <div class="search-field">
      <Search size={16} />
      <input
        aria-label="Cari perintah atau shortcut CLI"
        bind:value={query}
        placeholder="Cari mis. simpan nano, :wq, port terbuka, apt, brute-force…"
      />
      {#if query}
        <button class="icon-button" aria-label="Bersihkan pencarian" onclick={() => (query = '')}>
          <X size={14} />
        </button>
      {/if}
    </div>
  </div>

  <div class="cli-cat-strip" role="tablist" aria-label="Kategori Kamus CLI">
    {#each categories as cat (cat.id)}
      <button
        role="tab"
        aria-selected={activeCat === cat.id}
        class="cli-chip"
        class:active={activeCat === cat.id}
        style={`--chip-tint:${cat.tint}`}
        onclick={() => (activeCat = cat.id)}
      >
        {cat.label}
      </button>
    {/each}
  </div>

  {#if !filtered.length}
    <div class="empty-state panel">
      <BookOpen size={28} />
      <h3>Tidak ada entri yang cocok</h3>
      <p>Ubah kata kunci pencarian atau tambahkan perintah kustom Anda sendiri.</p>
    </div>
  {:else}
    <div class="cli-entries-grid" class:compact-list={compact}>
      {#each filtered as item (item.id)}
        <article class="panel cli-card" class:caution={item.isCaution}>
          <div class="cli-card-top">
            <span class="badge neutral">{item.category}</span>
            {#if item.isShortcut}
              <span class="badge shortcut-badge"><Keyboard size={11} /> Shortcut</span>
            {/if}
            {#if item.isCaution}
              <span class="badge danger"><ShieldAlert size={11} /> Hati-hati</span>
            {/if}
            <div class="cli-spacer"></div>
            <button
              class="icon-button"
              aria-label="Favoritkan"
              title="Tandai favorit"
              onclick={() => toggleFav(item.id)}
            >
              <Star
                size={14}
                fill={favorites.includes(item.id) ? '#F59E0B' : 'none'}
                color={favorites.includes(item.id) ? '#F59E0B' : 'currentColor'}
              />
            </button>
            {#if item.isCustom}
              <button
                class="icon-button danger-text"
                aria-label="Hapus entri kustom"
                onclick={() => removeCustom(item)}
              >
                <Trash2 size={14} />
              </button>
            {/if}
          </div>

          <h4>{item.title}</h4>
          <code class="cli-code">{item.code}</code>
          <p class="cli-desc">{item.description}</p>

          <div class="cli-actions">
            <button
              class="text-button"
              onclick={() =>
                navigator.clipboard
                  .writeText(item.code)
                  .then(() => onsuccess('Disalin ke clipboard.'))}
            >
              <Copy size={13} /> Salin
            </button>
            <div class="row-actions">
              {#if item.isShortcut}
                <button
                  class="button small primary"
                  disabled={!hasActiveTerminal}
                  title="Kirim urutan tombol langsung ke terminal aktif"
                  onclick={() => triggerShortcut(item)}
                >
                  <Send size={13} /> Kirim Shortcut
                </button>
              {:else}
                <button
                  class="button small secondary"
                  disabled={!hasActiveTerminal}
                  onclick={() => triggerCommand(item, false)}
                >
                  Tempel
                </button>
                <button
                  class="button small primary"
                  disabled={!hasActiveTerminal}
                  onclick={() => triggerCommand(item, true)}
                >
                  <CornerDownLeft size={13} /> Jalankan
                </button>
              {/if}
            </div>
          </div>
        </article>
      {/each}
    </div>
  {/if}
</section>

{#if createOpen}
  <Modal
    title="Tambah Kamus CLI / Shortcut Kustom"
    subtitle="Simpan perintah andalan atau kombinasi tombol khusus (mis. Esc :wq Enter)."
    onclose={() => (createOpen = false)}
  >
    <form onsubmit={saveCustom}>
      <div class="form-body">
        <div class="form-row">
          <label>
            Judul singkat
            <input
              bind:value={draftTitle}
              required
              maxlength="120"
              placeholder="Contoh: Reload HAProxy aman"
              data-initial-focus
            />
          </label>
          <label>
            Kategori
            <select bind:value={draftCat}>
              {#each categories.filter(c => c.id !== 'all' && c.id !== 'fav') as c}
                <option value={c.id}>{c.label}</option>
              {/each}
            </select>
          </label>
        </div>

        <label class="check-label">
          <input
            type="checkbox"
            bind:checked={draftShortcut}
            onchange={() => void updateKeyPreview()}
          />
          Ini adalah kombinasi tombol / shortcut editor (bukan teks perintah biasa)
        </label>

        <label>
          {draftShortcut ? 'Notasi tombol shortcut' : 'Perintah CLI'}
          <input
            bind:value={draftCode}
            oninput={() => void updateKeyPreview()}
            required
            class="code-input"
            placeholder={draftShortcut ? 'Contoh: Ctrl+X  atau  Esc :wq Enter' : 'sudo systemctl reload haproxy'}
          />
        </label>
        {#if draftShortcut && keyPreview}
          <p class="field-hint">{keyPreview}</p>
        {/if}

        <label>
          Penjelasan praktis
          <textarea
            bind:value={draftDesc}
            rows="3"
            placeholder="Catatan kegunaan atau parameter yang perlu diganti…"
          ></textarea>
        </label>

        <label class="check-label">
          <input type="checkbox" bind:checked={draftCaution} />
          Minta konfirmasi ekstra sebelum dijalankan (perintah berdampak tinggi)
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (createOpen = false)}>
          Batal
        </button>
        <button type="submit" class="button primary" disabled={busy}>Simpan ke Kamus</button>
      </div>
    </form>
  </Modal>
{/if}

<style>
  .cli-dict-wrap {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .cli-dict-wrap.compact {
    width: 360px;
    min-width: 340px;
    max-height: 100%;
    border-left: 1px solid var(--border, rgba(255, 255, 255, 0.09));
    background: var(--panel, #141821);
    padding: 12px;
    overflow: hidden;
  }
  .cli-compact-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }
  .cli-compact-header strong {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13.5px;
  }
  .cli-compact-header small {
    display: block;
    color: var(--muted, #8b95a7);
    font-size: 11.5px;
  }
  .cli-cat-strip {
    display: flex;
    gap: 6px;
    overflow-x: auto;
    padding-bottom: 6px;
  }
  .cli-chip {
    flex: 0 0 auto;
    padding: 5px 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.1);
    background: rgba(255, 255, 255, 0.03);
    color: var(--fg, #e6edf3);
    font-size: 12px;
    cursor: pointer;
  }
  .cli-chip.active {
    border-color: var(--chip-tint, #3fd0b4);
    background: color-mix(in srgb, var(--chip-tint, #3fd0b4) 20%, transparent);
    font-weight: 600;
  }
  .cli-entries-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(310px, 1fr));
    gap: 12px;
  }
  .cli-entries-grid.compact-list {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    flex: 1;
    padding-right: 4px;
  }
  .cli-card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 13px;
  }
  .cli-card-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .cli-spacer {
    flex: 1;
  }
  .cli-card h4 {
    margin: 0;
    font-size: 13.5px;
  }
  .cli-code {
    display: block;
    padding: 7px 9px;
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.28);
    font-family: 'JetBrains Mono', monospace;
    font-size: 12px;
    word-break: break-all;
  }
  .cli-desc {
    margin: 0;
    font-size: 12px;
    color: var(--muted, #8b95a7);
    line-height: 1.45;
    flex: 1;
  }
  .cli-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-top: 4px;
    gap: 8px;
  }
  .shortcut-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: #3fd0b4;
  }
</style>
