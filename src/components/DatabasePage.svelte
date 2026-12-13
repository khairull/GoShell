<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Database, FolderOpen, Play, LockKeyhole, Table2, X } from '@lucide/svelte';
  import { errorText } from '../lib/types';
  import { mod, shortcut } from '../lib/platform';
  let { onerror }: { onerror: (message: string) => void } = $props();
  let database = $state<{ id: string; name: string } | null>(null);
  let sql = $state("SELECT name, type FROM sqlite_master\nWHERE type IN ('table', 'view')\nORDER BY name;");
  let result = $state<{ columns: string[]; rows: (string | null)[][]; limited: boolean; elapsedMs: number } | null>(null);
  let busy = $state(false); let destroyed = false;
  async function open() {
    try {
      const selected = await invoke<{ id: string; name: string } | null>('database_open');
      if (!selected) return;
      if (destroyed) { await invoke('database_close', { databaseId: selected.id }); return; }
      if (database) await invoke('database_close', { databaseId: database.id });
      database = selected; result = null; await run();
    } catch (e) { onerror(errorText(e)); }
  }
  async function run() {
    if (!database || busy) return;
    busy = true;
    try { result = await invoke('database_query', { databaseId: database.id, sql }); }
    catch (e) { onerror(errorText(e)); }
    finally { busy = false; }
  }
  async function close() { if (database) await invoke('database_close', { databaseId: database.id }); database = null; result = null; }
  onDestroy(() => { destroyed = true; if (database) void invoke('database_close', { databaseId: database.id }).catch(() => {}); });
</script>

<div class="page-heading"><div><div class="eyebrow">JELAJAHI DATA</div><h1>Database</h1><p>Buka SQLite lokal dan periksa data tanpa mengubah berkas.</p></div><button class="button primary" onclick={open}><FolderOpen size={16}/>Buka SQLite</button></div>
<div class="notice"><LockKeyhole size={17}/><div><strong>Mode baca saja</strong><span>SELECT, WITH dan EXPLAIN · maksimal 1.000 baris · batas waktu 5 detik</span></div></div>
{#if database}
  <section class="panel sql-panel"><div class="section-heading"><h3><Database size={17}/>{database.name}</h3><button class="icon-button" aria-label="Tutup database" onclick={close}><X size={17}/></button></div><label class="sr-only" for="sql-input">Query SQL</label><textarea id="sql-input" class="sql-input" bind:value={sql} spellcheck="false" onkeydown={(e) => { if(mod(e) && e.key === 'Enter') { e.preventDefault(); void run(); } }}></textarea><div class="sql-actions"><span class="muted">{shortcut('Ctrl+Enter')} untuk menjalankan</span><button class="button primary small" disabled={busy} onclick={run}><Play size={14}/>{busy ? 'Menjalankan…' : 'Jalankan query'}</button></div></section>
  {#if result}<section class="panel results-panel"><div class="section-heading"><h3><Table2 size={17}/>Hasil query</h3><span class="muted">{result.rows.length} baris · {result.elapsedMs} ms{result.limited ? ' · dibatasi' : ''}</span></div><div class="result-scroll"><table><thead><tr>{#each result.columns as col}<th>{col}</th>{/each}</tr></thead><tbody>{#each result.rows as row}<tr>{#each row as cell}<td class:null-value={cell === null}>{cell === null ? 'NULL' : cell}</td>{/each}</tr>{/each}</tbody></table></div></section>{/if}
{:else}<div class="empty-state panel"><div class="large-icon"><Database size={30}/></div><h2>Mulai dari database lokal Anda</h2><p>Pilih berkas .sqlite, .sqlite3 atau .db.<br/>Berkas dibuka tanpa izin menulis.</p><button class="button secondary" onclick={open}><FolderOpen size={16}/>Pilih berkas SQLite</button></div>{/if}
<div class="roadmap-note"><Database size={16}/><span>PostgreSQL, MySQL/MariaDB, SQL Server, Redis, MongoDB dan ClickHouse tercantum pada tahap pengembangan berikutnya. Koneksi tersebut belum tersedia pada preview ini.</span></div>
