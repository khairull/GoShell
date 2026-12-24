<script lang="ts">
  // Rincian pembaruan team: yang menunggu persetujuan, atau bila tidak ada, yang terakhir masuk (padanan
  // TeamSyncUi.Details Windows).
  import { Code, Database, Globe, KeyRound, Link, Server } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import { teamSync } from '../lib/teamSync';
  import {
    changeLabel,
    kindLabel,
    type TeamChangeItem,
    type TeamChangeKind,
    type TeamRecordKind,
  } from '../lib/teamSyncPlan';

  let { onclose, onapply }: { onclose: () => void; onapply: () => void } = $props();

  const LIMIT = 200;
  const KIND_ORDER: TeamRecordKind[] = ['host', 'sshkey', 'snippet', 'portforward', 'database'];
  const CHANGE_ORDER: TeamChangeKind[] = ['added', 'updated', 'removed'];

  const waiting = $derived($teamSync.pending.length > 0);
  const list = $derived(waiting ? $teamSync.pending : ($teamSync.recent?.changes ?? []));

  function sorted(items: TeamChangeItem[]) {
    return [...items].sort(
      (a, b) =>
        KIND_ORDER.indexOf(a.kind) - KIND_ORDER.indexOf(b.kind) ||
        CHANGE_ORDER.indexOf(a.change) - CHANGE_ORDER.indexOf(b.change) ||
        a.label.localeCompare(b.label, undefined, { sensitivity: 'base' })
    );
  }

  function ago(at: number): string {
    const m = Math.round((Date.now() - at) / 60000);
    return m < 1 ? 'baru saja' : m < 60 ? `${m} menit lalu` : `${Math.round(m / 60)} jam lalu`;
  }

  const icons = { host: Server, sshkey: KeyRound, snippet: Code, portforward: Link, database: Database };
</script>

<Modal
  title={waiting ? 'Pembaruan team' : 'Pembaruan team terakhir'}
  subtitle={waiting
    ? 'Data di perangkat ini belum berubah. Pilih Sinkronkan untuk menerapkan semuanya.'
    : $teamSync.recent
      ? `Sudah diterapkan ${ago($teamSync.recent.at)}.`
      : ''}
  {onclose}
>
  <div class="form-body team-changes">
    {#each list as c (c.teamId)}
      <section>
        <h3>{c.teamName} <span class="muted">· dari {c.fromAdmin ? 'Admin' : 'Ketua'}</span></h3>
        <ul>
          {#each sorted(c.items).slice(0, LIMIT) as i (i.kind + i.recordId)}
            {@const Icon = icons[i.kind] ?? Server}
            <li>
              <Icon size={14} />
              <span class="label" title={i.label}>{i.label}</span>
              <small class="muted">{kindLabel(i.kind)}</small>
              <span class="change {i.change}">{changeLabel(i.change)}</span>
            </li>
          {/each}
          {#if c.items.length > LIMIT}<li class="muted">… dan {c.items.length - LIMIT} lainnya</li>{/if}
          {#if c.apiChanged}
            <li>
              <Globe size={14} />
              <span class="label">Koleksi API bersama</span>
              <small class="muted">API Client</small>
              <span class="change updated">berubah</span>
            </li>
          {/if}
        </ul>
      </section>
    {/each}
    {#if !list.length}<p class="muted">Tidak ada pembaruan team.</p>{/if}
  </div>
  <div class="modal-footer">
    <button class="button secondary" onclick={onclose} data-initial-focus={!waiting || undefined}>Tutup</button>
    {#if waiting}
      <button class="button primary" disabled={$teamSync.applying} onclick={onapply} data-initial-focus>
        {$teamSync.applying ? 'Menyinkronkan…' : 'Sinkronkan'}
      </button>
    {/if}
  </div>
</Modal>

<style>
  .team-changes {
    max-height: 420px;
    overflow: auto;
    min-width: 440px;
  }
  section + section {
    margin-top: 16px;
  }
  h3 {
    margin-bottom: 8px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 10px;
    color: var(--text-secondary);
  }
  .label {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .change {
    font-size: 10px;
    padding: 2px 7px;
    border-radius: 5px;
    background: var(--accent-faint);
    color: var(--accent);
    border: 1px solid var(--accent-line);
  }
  .change.added {
    background: #10b98122;
    color: #10b981;
    border-color: #10b98144;
  }
  .change.removed {
    background: var(--red-faint);
    color: var(--red);
    border-color: var(--red-line);
  }
</style>
