<script lang="ts">
  // Bilah "tanya dulu" di bawah strip tab: pembaruan aset dari Ketua/Admin yang menunggu persetujuan.
  import { RefreshCw, Users } from '@lucide/svelte';
  import { teamLater, teamSync } from '../lib/teamSync';
  import { barItems, named, teamSummaryText } from '../lib/teamSyncPlan';

  let { onapply, ondetails }: { onapply: (teamIds: string[]) => void; ondetails: () => void } = $props();

  const items = $derived(barItems($teamSync.pending, $teamSync.snoozed));
  const text = $derived(items.map(c => `${named(c.teamName)}: ${teamSummaryText(c)}`).join('  ·  '));
  const busy = $derived($teamSync.applying);
</script>

{#if items.length}
  <div class="team-sync-bar" role="status">
    <Users size={15} />
    <span class="text" title={text}>{text}</span>
    <button class="button primary small" disabled={busy} onclick={() => onapply(items.map(c => c.teamId))}>
      <RefreshCw size={13} />{busy ? 'Menyinkronkan…' : 'Sinkronkan'}
    </button>
    <button class="button secondary small" disabled={busy} onclick={ondetails}>Lihat</button>
    <button
      class="button secondary small"
      disabled={busy}
      title="Sembunyikan sampai ada pembaruan yang lebih baru. Tetap bisa dibuka dari menu Team."
      onclick={teamLater}>Nanti</button
    >
  </div>
{/if}

<style>
  .team-sync-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 16px;
    border-bottom: 1px solid var(--accent-line);
    background: var(--accent-faint);
    color: var(--accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 500;
    font-size: 12.5px;
  }
</style>
