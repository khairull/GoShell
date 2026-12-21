<script lang="ts">
  // AGEN-AI: kartu persetujuan perintah agen (padanan Agent/AgentApproval.cs di Windows). Backend hanya mengirim satu
  // permintaan pada satu waktu; batas waktu 5 menit ditangani backend (event agent-approval-closed).
  import { TriangleAlert } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import { classBadge } from '../lib/agent';
  import type { ApprovalRequest } from '../lib/agent';

  let {
    request,
    onanswer,
  }: {
    request: ApprovalRequest;
    /** Perintah (boleh diedit) = jalankan; null = tolak. */
    onanswer: (command: string | null) => void;
  } = $props();

  let text = $state('');
  $effect(() => {
    text = request.command;
  });
  const badge = $derived(classBadge(request.class));
  const warn = $derived(
    request.warning && ['dangerous', 'sensitive', 'uncertain'].includes(request.class) ? request.warning : null
  );
  const edited = $derived(text.replace(/\r\n?/g, '\n').trim());
  /** Jumlah baris kiriman agen (bentuk baku seperti normalize_command di core). */
  const lines = $derived(
    request.command
      .replace(/\r\n?/g, '\n')
      .split('\n')
      .map(l => l.trimEnd())
      .join('\n')
      .trim()
      .split('\n').length
  );

  function run(e: SubmitEvent) {
    e.preventDefault();
    if (edited) onanswer(edited);
  }
</script>

{#if request.shots}
<Modal title={request.title ?? `${request.agentLabel} meminta skrinsut`} onclose={() => onanswer(null)} dismissible={false} wide>
  <form onsubmit={e => { e.preventDefault(); onanswer('ok'); }}>
    <div class="form-body approval">
      {#if request.reason.trim()}
        <p class="approval-reason">Alasan agen: {request.reason.trim()}</p>
      {/if}
      <ul class="approval-shots">
        {#each request.shots as s}<li>{s}</li>{/each}
      </ul>
      {#if request.warning}
        <p class="approval-warn" style="--c:#F97316"><TriangleAlert size={15} />{request.warning}</p>
      {/if}
    </div>
    <div class="modal-footer">
      <button class="button secondary" type="button" onclick={() => onanswer(null)} data-initial-focus>Tolak</button>
      <button class="button primary">Berikan</button>
    </div>
  </form>
</Modal>
{:else}
<Modal title={`${request.agentLabel} meminta izin menjalankan perintah`} onclose={() => onanswer(null)} dismissible={false} wide>
  <form onsubmit={run}>
    <div class="form-body approval">
      <div class="approval-server">
        <span class="muted">Server:</span>
        <strong>{request.server}</strong>
        <span class="approval-badge" style={`--c:${badge.color}`}>{badge.text}</span>
      </div>
      {#if request.reason.trim()}
        <p class="approval-reason">Alasan agen: {request.reason.trim()}</p>
      {/if}
      <p class="muted approval-label">
        {lines > 1 ? `Perintah (${lines} baris, dijalankan utuh di subshell):` : 'Perintah:'}
      </p>
      <textarea
        bind:value={text}
        rows={Math.min(Math.max(lines, 4), 16)}
        spellcheck="false"
        autocomplete="off"
        aria-label="Perintah yang akan dijalankan"
        data-initial-focus
      ></textarea>
      {#if warn}
        <p class="approval-warn" style={`--c:${badge.color}`}><TriangleAlert size={15} />{warn}</p>
      {/if}
      <p class="muted approval-note">
        Perintah diketik ke tab terminal server dan terlihat di sana. Kamu bisa mengeditnya dulu. Ingat: agen bisa
        terpengaruh isi server (log/berkas) — periksa perintah sebelum menyetujui.
      </p>
    </div>
    <div class="modal-footer">
      <button class="button secondary" type="button" onclick={() => onanswer(null)}>Tolak</button>
      <button class={`button ${request.class === 'dangerous' ? 'destructive' : 'primary'}`} disabled={!edited}>
        Jalankan
      </button>
    </div>
  </form>
</Modal>
{/if}

<style>
  .approval-shots {
    margin: 0;
    padding-left: 18px;
    max-height: 260px;
    overflow: auto;
    font-size: 12.5px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  .approval {
    min-width: 460px;
  }
  .approval-server {
    display: flex;
    gap: 8px;
    align-items: center;
    font-size: 13px;
  }
  .approval-badge {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 6px 2px;
    border-radius: 4px;
    color: var(--c);
    background: color-mix(in srgb, var(--c) 18%, transparent);
  }
  .approval-label {
    margin: 0;
    font-size: 12px;
  }
  .approval-reason {
    font-size: 13px;
    color: var(--text-secondary);
    margin: 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  textarea {
    font-family: 'JetBrains Mono', 'Cascadia Mono', monospace;
    font-size: 13px;
    min-height: 64px;
    max-height: 320px;
    resize: vertical;
  }
  .approval-warn {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    font-size: 13px;
    font-weight: 600;
    color: var(--c);
    margin: 0;
  }
  .approval-note {
    font-size: 12px;
    line-height: 1.6;
    margin: 0;
  }
</style>
