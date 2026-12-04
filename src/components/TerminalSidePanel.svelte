<script lang="ts">
  import {
    BookOpen,
    Clock3,
    Copy,
    CornerDownLeft,
    FileCode2,
    Plus,
    Search,
    Send,
    Trash2,
    X,
  } from '@lucide/svelte';
  import CliDictionary from './CliDictionary.svelte';
  import type { Snippet } from '../lib/types';
  import { snippetMatchesHost } from '../lib/snippets';

  export type SidePanelTab = 'cli' | 'snippets' | 'history';

  let {
    activeTab,
    activeHostId,
    snippets,
    history,
    hasActiveTerminal,
    ontabchange,
    onclose,
    onsendraw,
    onpaste,
    oncreatesnippet,
    onsaveassnippet,
    onclearhistory,
    onerror,
    onsuccess,
    confirm,
  }: {
    activeTab: SidePanelTab;
    activeHostId?: string;
    snippets: Snippet[];
    history: string[];
    hasActiveTerminal: boolean;
    ontabchange: (t: SidePanelTab) => void;
    onclose: () => void;
    onsendraw: (seq: string) => void;
    onpaste: (text: string, execute: boolean) => void;
    oncreatesnippet: () => void;
    onsaveassnippet: (cmd: string) => void;
    onclearhistory: () => void;
    onerror: (msg: string) => void;
    onsuccess: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  let snippetQuery = $state('');
  let historyQuery = $state('');
  let showAllHostSnippets = $state(false);

  const filteredSnippets = $derived(
    snippets.filter(s => {
      if (!showAllHostSnippets && !snippetMatchesHost(s.id, activeHostId)) return false;
      if (!snippetQuery.trim()) return true;
      const q = snippetQuery.toLowerCase();
      return s.label.toLowerCase().includes(q) || s.command.toLowerCase().includes(q);
    })
  );

  const filteredHistory = $derived(
    history.filter(cmd => {
      if (!historyQuery.trim()) return true;
      return cmd.toLowerCase().includes(historyQuery.toLowerCase());
    })
  );
</script>

<aside class="cli-side-panel panel" aria-label="Panel bantu terminal">
  <div class="side-panel-tabs">
    <div class="segmented" role="tablist">
      <button
        role="tab"
        aria-selected={activeTab === 'snippets'}
        class:active={activeTab === 'snippets'}
        onclick={() => ontabchange('snippets')}
      >
        <FileCode2 size={13} />Snippets
      </button>
      <button
        role="tab"
        aria-selected={activeTab === 'history'}
        class:active={activeTab === 'history'}
        onclick={() => ontabchange('history')}
      >
        <Clock3 size={13} />Riwayat
      </button>
      <button
        role="tab"
        aria-selected={activeTab === 'cli'}
        class:active={activeTab === 'cli'}
        onclick={() => ontabchange('cli')}
      >
        <BookOpen size={13} />Kamus
      </button>
    </div>
    <button class="icon-button" aria-label="Tutup panel samping" onclick={onclose}>
      <X size={15} />
    </button>
  </div>

  {#if activeTab === 'cli'}
    <CliDictionary
      compact
      {hasActiveTerminal}
      {onsendraw}
      {onpaste}
      {onerror}
      {onsuccess}
      {confirm}
    />
  {:else if activeTab === 'snippets'}
    <div class="side-section">
      <div class="side-section-head">
        <strong>Snippets Vault ({snippets.length})</strong>
        <button class="button secondary small" onclick={oncreatesnippet}>
          <Plus size={13} />Baru
        </button>
      </div>
      <div class="search-field">
        <Search size={15} />
        <input bind:value={snippetQuery} placeholder="Cari snippet…" aria-label="Cari snippet" />
        {#if snippetQuery}
          <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (snippetQuery = '')}>
            <X size={13} />
          </button>
        {/if}
      </div>
      {#if !filteredSnippets.length}
        <div class="compact-empty">
          <FileCode2 size={24} />
          <p>{snippets.length ? 'Tidak ada snippet cocok.' : 'Belum ada snippet di vault.'}</p>
        </div>
      {:else}
        <div class="side-list">
          {#each filteredSnippets as s (s.id)}
            <article class="panel side-item">
              <strong>{s.label}</strong>
              <code class="side-code">{s.command}</code>
              <div class="row-actions">
                <button
                  class="button secondary small"
                  disabled={!hasActiveTerminal}
                  onclick={() => onpaste(s.command, false)}
                  title="Tempel ke terminal tanpa Enter"
                >
                  <Send size={12} />Tempel
                </button>
                <button
                  class="button primary small"
                  disabled={!hasActiveTerminal}
                  onclick={() => onpaste(s.command, true)}
                  title="Kirim & jalankan (Enter)"
                >
                  <CornerDownLeft size={12} />Jalankan
                </button>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  {:else}
    <div class="side-section">
      <div class="side-section-head">
        <strong>Riwayat Sesi ({history.length})</strong>
        {#if history.length}
          <button class="icon-button danger-text" title="Bersihkan riwayat sesi ini" onclick={onclearhistory}>
            <Trash2 size={14} />
          </button>
        {/if}
      </div>
      <p class="field-hint">
        Hanya tersimpan sementara di memori selama tab ini terbuka (otomatis dihapus saat tab ditutup atau vault dikunci).
      </p>
      <div class="search-field">
        <Search size={15} />
        <input bind:value={historyQuery} placeholder="Cari perintah di sesi ini…" aria-label="Cari riwayat perintah" />
        {#if historyQuery}
          <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (historyQuery = '')}>
            <X size={13} />
          </button>
        {/if}
      </div>
      {#if !filteredHistory.length}
        <div class="compact-empty">
          <Clock3 size={24} />
          <p>{history.length ? 'Tidak ada perintah cocok.' : 'Perintah yang Anda jalankan di tab ini akan muncul di sini.'}</p>
        </div>
      {:else}
        <div class="side-list">
          {#each filteredHistory as cmd, i (`${i}-${cmd}`)}
            <article class="panel side-item">
              <code class="side-code">{cmd}</code>
              <div class="row-actions">
                <button
                  class="button secondary small"
                  disabled={!hasActiveTerminal}
                  onclick={() => onpaste(cmd, false)}
                >
                  <Send size={12} />Tempel
                </button>
                <button
                  class="button primary small"
                  disabled={!hasActiveTerminal}
                  onclick={() => onpaste(cmd, true)}
                >
                  <CornerDownLeft size={12} />Jalankan
                </button>
                <button
                  class="icon-button"
                  title="Simpan sebagai Snippet"
                  onclick={() => onsaveassnippet(cmd)}
                >
                  <Copy size={13} />
                </button>
              </div>
            </article>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</aside>

<style>
  .side-panel-tabs {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin-bottom: 10px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--border, rgba(148, 163, 184, 0.16));
  }
  .side-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .side-section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .side-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .side-item {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .side-code {
    display: block;
    font-family: "JetBrains Mono", monospace;
    font-size: 12px;
    white-space: pre-wrap;
    word-break: break-all;
    padding: 6px 8px;
    border-radius: 6px;
    background: rgba(0, 0, 0, 0.22);
    max-height: 110px;
    overflow-y: auto;
  }
</style>
