<script lang="ts">
  // AGEN-AI: halaman Agen AI (padanan Views/AgentPage.cs di Windows) — katalog agen, agen yang berjalan + kill switch,
  // riwayat perintah agen 7 hari dari audit, dan cara kerja/pengaman.
  import { invoke } from '@tauri-apps/api/core';
  import { Bot, Check, OctagonX, Play, RefreshCw, ShieldCheck, TriangleAlert } from '@lucide/svelte';
  import { agentColor, auditDetail, auditKind, installHint } from '../lib/agent';
  import type { AgentCatalog, AgentView } from '../lib/agent';
  import type { AuditEntry, Tab } from '../lib/types';
  import { errorText } from '../lib/types';
  import { isMac } from '../lib/platform';

  let {
    agents,
    tabs,
    onopen,
    onshowtab,
    onerror,
  }: {
    agents: AgentView[];
    tabs: Tab[];
    onopen: (agent: string, label: string) => void;
    onshowtab: (sessionId: string) => void;
    onerror: (message: string) => void;
  } = $props();

  let catalog = $state<AgentCatalog | null>(null);
  let history = $state<AuditEntry[] | null>(null);
  let historyError = $state(false);
  let busy = $state(false);

  async function refresh() {
    busy = true;
    try {
      catalog = await invoke<AgentCatalog>('agent_catalog');
    } catch (e) {
      onerror(errorText(e));
    }
    try {
      const report = await invoke<{ entries: AuditEntry[] }>('audit_list');
      const since = Date.now() - 7 * 24 * 3600 * 1000;
      history = report.entries
        .filter(e => e.kind.startsWith('ai.') && e.ts >= since)
        .sort((a, b) => b.ts - a.ts)
        .slice(0, 40);
      historyError = false;
    } catch {
      history = [];
      historyError = true;
    } finally {
      busy = false;
    }
  }

  $effect(() => {
    void refresh();
  });

  function running(agent: string) {
    return agents.filter(a => a.agent === agent).length;
  }

  function tabTitle(sessionId: string): string {
    return tabs.find(t => t.id === sessionId)?.title ?? 'tab sudah ditutup';
  }

  async function stop(a: AgentView) {
    if (!a.agentTab) return;
    try {
      await invoke('agent_stop', { sessionId: a.agentTab });
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function when(ts: number): string {
    const d = new Date(ts);
    const today = new Date().toDateString() === d.toDateString();
    const hm = d.toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' });
    return today ? hm : `${d.toLocaleDateString('id-ID', { day: 'numeric', month: 'short' })} ${hm}`;
  }

  const howItWorks = [
    'Agen hanya menyentuh server lewat GoShell: perintahnya diketik di tab terminal yang terlihat, berdampingan dengan tab agen.',
    'Setiap perintah menunggu persetujuanmu — bisa diedit atau ditolak. Perintah berbahaya, sensitif, atau tidak pasti diberi tanda.',
    'Ketik apa pun di tab server = ambil alih; agen berhenti mengetik di tab itu sampai kamu mengembalikannya (tombol di bilah tab).',
    'Output disaring (kata sandi, token, kunci privat) sebelum dikirim ke penyedia AI. Kredensial server tetap di vault.',
    'Hentikan agen di sini atau dengan menutup tab agen: akses ke semua server langsung dicabut. Mengunci vault menghentikan semua agen.',
    'Semua aktivitas agen tercatat di Audit. Pengaturan agen hanya di perangkat ini — tidak ikut sinkronisasi atau Team.',
  ];
</script>

<div class="page-heading">
  <div>
    <h1>Agen AI</h1>
    <p>CLI agen AI resmi bekerja di servermu lewat tab terminal yang terlihat — setiap perintah menunggu persetujuanmu.</p>
  </div>
  <button class="button secondary" disabled={busy} onclick={refresh}><RefreshCw size={15} />Muat ulang</button>
</div>

{#if catalog && !catalog.enabled}
  <div class="notice">
    <TriangleAlert size={18} />
    <div>
      <strong>Agen AI dimatikan</strong><span>Variabel lingkungan GOSHELL_AGENT_AI=0 aktif pada proses GoShell ini.</span>
    </div>
  </div>
{:else if catalog && !catalog.bridge}
  <div class="notice">
    <TriangleAlert size={18} />
    <div>
      <strong>goshell-bridge tidak ditemukan</strong>
      <span>{isMac ? 'Pasang ulang GoShell.app dari berkas .dmg' : 'Pasang ulang paket GoShell (.deb/.AppImage)'}, atau saat pengembangan jalankan cargo build -p goshell-bridge.</span>
    </div>
  </div>
{/if}

<div class="agent-grid">
  {#each catalog?.agents ?? [] as a (a.id)}
    {@const n = running(a.id)}
    <div class="panel agent-card" style={`--agent:${agentColor(a.id)}`}>
      <div class="agent-card-head">
        <span class="agent-icon"><Bot size={20} /></span>
        <div>
          <strong>{a.label}</strong>
          <small class="muted">
            {a.path ? (n > 0 ? `Terpasang · ${n} berjalan` : 'Terpasang') : 'Belum terpasang'}
          </small>
        </div>
      </div>
      {#if a.path}
        <code class="agent-path" title={a.path}>{a.path}</code>
      {:else}
        <p class="muted agent-hint">{installHint(a.id)}</p>
      {/if}
      <button
        class="button primary small"
        disabled={!a.path || !catalog?.enabled || !catalog?.bridge}
        onclick={() => onopen(a.id, a.label)}
      >
        <Play size={13} />Buka tab
      </button>
    </div>
  {/each}
</div>

<h2 class="agent-section">Agen berjalan</h2>
{#if !agents.length}
  <p class="muted">Belum ada agen yang berjalan. Buka salah satu agen di atas.</p>
{:else}
  <div class="agent-list">
    {#each agents as a (a.tokenHint)}
      <div class="panel agent-row" style={`--agent:${agentColor(a.agent)}`}>
        <span class="agent-icon"><Bot size={18} /></span>
        <div class="agent-row-body">
          <button class="text-button" disabled={!a.agentTab} onclick={() => a.agentTab && onshowtab(a.agentTab)}>
            <strong>{a.label}</strong>
          </button>
          {#if !a.tabs.length}
            <small class="muted">Belum mengakses server</small>
          {:else}
            {#each a.tabs as t (t.sessionId)}
              <small>
                <button class="text-button" onclick={() => onshowtab(t.sessionId)}>{tabTitle(t.sessionId)}</button>
                <span class="muted">· {t.tabId}</span>
                {#if t.takenOver}<span class="badge" style="--c:#F97316">diambil alih</span>{/if}
                {#if t.running}<code>{t.running}</code>{:else if t.busy}<span class="muted">· sibuk</span>{/if}
              </small>
            {/each}
          {/if}
        </div>
        <button
          class="button destructive small"
          title="Cabut akses agen ke semua server dan batalkan perintah yang berjalan"
          onclick={() => stop(a)}
        >
          <OctagonX size={14} />Hentikan
        </button>
      </div>
    {/each}
  </div>
{/if}

<h2 class="agent-section">Riwayat perintah agen (7 hari)</h2>
{#if history === null}
  <p class="muted">Memuat…</p>
{:else if !history.length}
  <p class="muted">{historyError ? 'Audit log tidak bisa dibaca.' : 'Belum ada aktivitas agen dalam 7 hari terakhir.'}</p>
{:else}
  <div class="agent-list">
    {#each history as e (e.seq)}
      {@const k = auditKind(e.kind)}
      {@const detail = auditDetail(e.detail)}
      <div class="agent-history">
        <code class="muted">{when(e.ts)}</code>
        <span class="badge agent-kind" style={`--c:${k.color}`}>{k.label}</span>
        <div class="agent-history-body">
          <span>{e.target || '—'}</span>
          {#if detail}<code class="muted" title={e.detail}>{detail}</code>{/if}
        </div>
        {#if e.ok}<Check size={14} color="#22C55E" />{:else}<TriangleAlert size={14} color="#E5484D" />{/if}
      </div>
    {/each}
  </div>
{/if}

<h2 class="agent-section"><ShieldCheck size={16} />Cara kerja & pengaman</h2>
<ul class="agent-how">
  {#each howItWorks as line}<li>{line}</li>{/each}
</ul>

<style>
  .agent-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
    gap: 12px;
    margin-top: 14px;
  }
  .agent-card {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px;
    border-top: 3px solid var(--agent);
  }
  .agent-card-head {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .agent-card-head div {
    display: flex;
    flex-direction: column;
  }
  .agent-icon {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    color: var(--agent);
    background: color-mix(in srgb, var(--agent) 16%, transparent);
    flex: none;
  }
  .agent-path {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-secondary);
  }
  .agent-hint {
    font-size: 12px;
    line-height: 1.6;
  }
  .agent-card .button {
    align-self: flex-start;
  }
  .agent-section {
    display: flex;
    gap: 7px;
    align-items: center;
    font-size: 15px;
    margin: 24px 0 10px;
  }
  .agent-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .agent-row {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 10px 14px;
  }
  .agent-row-body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .agent-row-body small {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .agent-row-body code {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 420px;
  }
  .agent-history {
    display: grid;
    grid-template-columns: 92px 128px 1fr auto;
    gap: 12px;
    align-items: center;
    padding: 7px 10px;
    border-radius: 8px;
    font-size: 12.5px;
  }
  .agent-history:hover {
    background: var(--hover);
  }
  .agent-history-body {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .agent-history-body > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .agent-history-body code {
    font-size: 11.5px;
  }
  .badge[style*='--c'] {
    color: var(--c);
    background: color-mix(in srgb, var(--c) 16%, transparent);
    justify-self: start;
  }
  .agent-how {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    line-height: 1.6;
    color: var(--text-secondary);
  }
</style>
