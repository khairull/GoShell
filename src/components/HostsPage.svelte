<script lang="ts">
  import { mod } from '../lib/platform';
  import { markTeamDirty, sendTeamChanges } from '../lib/teamSync';
  import { sentText } from '../lib/teamSyncPlan';
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    Server,
    Plus,
    Search,
    X,
    LayoutGrid,
    List,
    Ellipsis,
    Pencil,
    Copy,
    Trash2,
    KeyRound,
    ArrowUpRight,
    Eye,
    EyeOff,
    Check,
    ChevronDown,
    PackageCheck,
    Users,
    LoaderCircle,
    ShieldAlert,
    ShieldCheck,
    Upload,
    Square,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import type { ApiError, Host, ServerUpdateInfo, Tab, TeamSummary } from '../lib/types';
  import { errorText, getRevealDurationMs } from '../lib/types';
  import { dedupeHostsByIdentity } from '../lib/multiTeam';
  import { buildPlan, updateBadge } from '../lib/hostUpdatePlan';
  import { recordResult, runUpdateQueue, stopUpdateCheck, updateProgress, updateResults } from '../lib/hostUpdates';

  let {
    hosts,
    tabs,
    oncreate,
    onedit,
    onconnect,
    ondelete,
    onduplicate,
    onrefresh,
    requestTrust,
    onerror,
    onsuccess,
  }: {
    hosts: Host[];
    tabs: Tab[];
    oncreate: () => void;
    onedit: (h: Host) => void;
    onconnect: (h: Host) => void;
    ondelete: (h: Host) => void;
    onduplicate: (h: Host) => void;
    onrefresh?: () => Promise<void>;
    requestTrust?: (e: ApiError) => Promise<boolean>;
    onerror?: (msg: string) => void;
    onsuccess?: (msg: string) => void;
  } = $props();

  let vpn = $state<{ active: boolean; interfaces: string[] }>({ active: false, interfaces: [] });
  let teams = $state<TeamSummary[]>([]);
  let importingSsh = $state(false);
  let vpnTimer: ReturnType<typeof setInterval> | undefined;

  // Modal lihat password host
  let revealHost = $state<Host | null>(null);
  let revealMaster = $state('');
  let revealSecret = $state('');
  let revealBusy = $state(false);
  let revealError = $state('');
  let revealTimer: ReturnType<typeof setTimeout> | undefined;

  // Modal bagikan host ke Team
  let shareHosts = $state<Host[]>([]);
  let shareTeamId = $state('');
  let shareStripSecrets = $state(false);
  let shareBusy = $state(false);

  const selectedShareTeam = $derived(teams.find(t => t.id === shareTeamId) ?? null);
  const canManageShareTeam = $derived(
    selectedShareTeam ? ['master', 'admin'].includes(selectedShareTeam.role) : false
  );

  function closeRevealModal() {
    clearTimeout(revealTimer);
    revealHost = null;
    revealMaster = '';
    revealSecret = '';
    revealError = '';
  }

  async function submitRevealHost(e: SubmitEvent) {
    e.preventDefault();
    if (!revealHost || revealBusy) return;
    revealBusy = true;
    revealError = '';
    try {
      const plain = await invoke<string>('vault_reveal_host_password', {
        hostId: revealHost.id,
        masterPassword: revealMaster,
      });
      revealSecret = plain;
      revealMaster = '';
      clearTimeout(revealTimer);
      revealTimer = setTimeout(() => {
        revealSecret = '';
      }, getRevealDurationMs());
    } catch (err) {
      revealError = errorText(err);
    } finally {
      revealBusy = false;
    }
  }

  async function copySecret(text: string) {
    try {
      await invoke('clipboard_write', { text });
      onsuccess?.('Password disalin ke clipboard.');
    } catch {
      await navigator.clipboard.writeText(text).catch(() => {});
      onsuccess?.('Password disalin ke clipboard.');
    }
  }

  function openShareToTeam(targets: Host[]) {
    menu = '';
    if (!teams.length) {
      onerror?.('Belum ada Team aktif. Buat atau gabung Team terlebih dahulu di menu Team.');
      return;
    }
    shareHosts = targets;
    shareTeamId = teams[0].id;
    shareStripSecrets = false;
  }

  async function submitShareToTeam(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedShareTeam || !shareHosts.length || shareBusy) return;
    shareBusy = true;
    try {
      for (const h of shareHosts) {
        await invoke('team_set_record_scope', {
          kind: 'host',
          recordId: h.id,
          teamId: canManageShareTeam ? selectedShareTeam.id : null,
          proposedTeamId: !canManageShareTeam ? selectedShareTeam.id : null,
          stripSecrets: canManageShareTeam && shareStripSecrets,
        });
      }
      const n = shareHosts.length;
      const tname = selectedShareTeam.name;
      shareHosts = [];
      selected = [];
      const sent = await sendTeamChanges(selectedShareTeam.id);
      await onrefresh?.();
      onsuccess?.(
        sentText(
          canManageShareTeam
            ? `${n} host ditambahkan ke team "${tname}" dan disinkronkan.`
            : `${n} host diusulkan ke team "${tname}" dan disinkronkan.`,
          sent
        )
      );
    } catch (err) {
      markTeamDirty(); // sebagian host mungkin sudah telanjur ditandai
      onerror?.(errorText(err));
    } finally {
      shareBusy = false;
    }
  }

  async function unshareFromTeam(host: Host) {
    menu = '';
    try {
      await invoke('team_set_record_scope', {
        kind: 'host',
        recordId: host.id,
        teamId: null,
        proposedTeamId: null,
        stripSecrets: false,
      });
      const sent = await sendTeamChanges(host.teamId ?? host.proposedTeamId ?? '');
      await onrefresh?.();
      onsuccess?.(sentText(`Host "${host.label || host.hostname}" dikembalikan ke pribadi.`, sent));
    } catch (err) {
      onerror?.(errorText(err));
    }
  }

  async function refreshTeams() {
    try {
      teams = await invoke<TeamSummary[]>('teams_list');
    } catch {
      teams = [];
    }
  }

  async function refreshVpn() {
    try {
      vpn = await invoke<{ active: boolean; interfaces: string[] }>('vpn_status');
    } catch {}
  }

  async function importSshConfig(customFile = false) {
    importingSsh = true;
    try {
      const res = await invoke<{ cancelled: boolean; imported: number; skipped: number }>(
        'ssh_import_config',
        { customFile }
      );
      if (!res.cancelled) {
        await onrefresh?.();
        onsuccess?.(
          `Impor SSH selesai: ${res.imported} host ditambahkan${res.skipped ? `, ${res.skipped} dilewati (sudah ada)` : ''}.`
        );
      }
    } catch (e) {
      if (!customFile) {
        // Jika ~/.ssh/config belum ada, langsung tawarkan pilih file kustom
        try {
          const res = await invoke<{ cancelled: boolean; imported: number; skipped: number }>(
            'ssh_import_config',
            { customFile: true }
          );
          if (!res.cancelled) {
            await onrefresh?.();
            onsuccess?.(`Impor SSH selesai: ${res.imported} host ditambahkan.`);
          }
        } catch (e2) {
          onerror?.(errorText(e2));
        }
      } else {
        onerror?.(errorText(e));
      }
    } finally {
      importingSsh = false;
    }
  }

  onMount(() => {
    void refreshVpn();
    void refreshTeams();
    vpnTimer = setInterval(() => void refreshVpn(), 15000);
  });
  onDestroy(() => {
    clearInterval(vpnTimer);
    clearTimeout(revealTimer);
  });

  let search = $state('');
  let listView = $state(false);
  let byOs = $state(false);
  let scopeFilter = $state<'all' | 'personal' | 'team'>('all');
  let hidden = $state(false);
  let menu = $state('');
  let selected = $state<string[]>([]);
  let collapsed = $state<string[]>([]);

  let checkingHost = $state<Host | null>(null);
  let updateBusy = $state(false);
  let updateInfo = $state<ServerUpdateInfo | null>(null);

  const hasTeamHosts = $derived(hosts.some(h => !!h.teamId));
  const dedupedHosts = $derived(dedupeHostsByIdentity(hosts, teams));

  const filtered = $derived(
    dedupedHosts
      .filter(g => {
        const h = g.host;
        if (scopeFilter === 'personal' && !g.hasPersonal) return false;
        if (scopeFilter === 'team' && g.teamIds.length === 0) return false;
        return [h.label, h.hostname, h.username, h.group, h.os, ...h.tags, ...g.teamNames]
          .join(' ')
          .toLowerCase()
          .includes(search.toLowerCase());
      })
      .sort((a, b) => (a.host.label || a.host.hostname).localeCompare(b.host.label || b.host.hostname))
  );

  const groups = $derived(
    [...new Set(filtered.map(g => (byOs ? g.host.os : g.host.group) || 'Tanpa grup'))].sort((a, b) =>
      a === 'Tanpa grup' ? 1 : b === 'Tanpa grup' ? -1 : a.localeCompare(b)
    )
  );

  /** Kartu dalam urutan tampil (grup, lalu urutan dalam grup) — urutan antrean cek update. */
  const ordered = $derived(
    groups.flatMap(g => filtered.filter(item => ((byOs ? item.host.os : item.host.group) || 'Tanpa grup') === g))
  );

  /** Id semua salinan host (salinan identik di beberapa team memakai hasil cek yang sama). */
  function copyIds(host: Host): string[] {
    return dedupedHosts.find(g => g.records.some(r => r.id === host.id))?.records.map(r => r.id) ?? [host.id];
  }

  /** Cek satu host; bila host key belum dipercaya, minta konfirmasi pengguna lalu ulangi sekali. */
  async function checkHostUpdates(hostId: string): Promise<ServerUpdateInfo> {
    try {
      return await invoke<ServerUpdateInfo>('server_check_updates', { hostId });
    } catch (e) {
      if ((e as ApiError).challenge && requestTrust && (await requestTrust(e as ApiError)))
        return await invoke<ServerUpdateInfo>('server_check_updates', { hostId });
      throw e;
    }
  }

  /** Cek update paket host terpilih (atau semua yang tampil): satu server sekali jalan, jeda 2 detik. */
  async function checkAllUpdates() {
    if ($updateProgress) {
      onsuccess?.('Pengecekan update masih berjalan');
      return;
    }
    const plan = buildPlan(
      ordered.map(item => ({
        primaryId: item.host.id,
        label: item.host.label || item.host.hostname,
        os: item.host.os,
        copyIds: item.records.map(r => r.id),
      })),
      selected.length ? selected : ordered.map(item => item.host.id)
    );
    if (!plan.length) {
      onerror?.('Belum ada host untuk diperiksa');
      return;
    }
    onsuccess?.(`Memeriksa update paket di ${plan.length} server, satu per satu…`);
    await runUpdateQueue(plan, checkHostUpdates, errorText);
  }

  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter(s => s !== id) : [...selected, id];
  }

  async function checkUpdates(host: Host) {
    menu = '';
    checkingHost = host;
    updateInfo = null;
    updateBusy = true;
    try {
      updateInfo = await invoke<ServerUpdateInfo>('server_check_updates', { hostId: host.id });
      recordResult(copyIds(host), { state: 'done', info: updateInfo, at: Date.now() });
    } catch (e) {
      if ((e as ApiError).challenge && requestTrust && (await requestTrust(e as ApiError))) {
        updateBusy = false;
        return checkUpdates(host);
      }
      checkingHost = null;
      onerror?.(errorText(e));
    } finally {
      updateBusy = false;
    }
  }
</script>

<div class="page-heading">
  <div>
    <h1>
      Hosts
      {#if vpn.active}
        <span class="badge success" style="font-size:11px;vertical-align:middle;margin-left:8px" title={`Interface VPN aktif: ${vpn.interfaces.join(', ')}`}>
          <ShieldCheck size={12} /> VPN: {vpn.interfaces.join(', ')}
        </span>
      {:else}
        <span class="badge neutral" style="font-size:11px;vertical-align:middle;margin-left:8px" title="Tidak ada interface VPN (tun/wg/ppp/tailscale) yang terdeteksi">
          VPN Nonaktif
        </span>
      {/if}
    </h1>
    <p>{dedupedHosts.length} server · {tabs.filter(t => t.state === 'connected').length} terhubung</p>
  </div>
  <div class="row-actions">
    <button
      class="button secondary"
      title={$updateProgress
        ? 'Sedang memeriksa update paket server…'
        : selected.length
          ? `Periksa paket yang perlu diperbarui di ${selected.length} host terpilih — satu server sekali jalan, baca-saja via SSH`
          : 'Periksa paket yang perlu diperbarui di semua host yang tampil — satu server sekali jalan, baca-saja via SSH'}
      onclick={() => void checkAllUpdates()}
    >
      {#if $updateProgress}<LoaderCircle size={15} class="spin" />{:else}<PackageCheck size={15} />{/if}Cek update
    </button>
    <button
      class="button secondary"
      disabled={importingSsh}
      title="Impor daftar host dari ~/.ssh/config atau berkas SSH config lain"
      onclick={() => void importSshConfig(false)}
    >
      <Upload size={15} />{importingSsh ? 'Mengimpor…' : 'Impor SSH Config'}
    </button>
    <button class="button primary" onclick={oncreate}><Plus size={17} />Tambahkan host</button>
  </div>
</div>

{#if $updateProgress}
  {@const run = $updateProgress}
  <div class="update-run" role="status">
    <LoaderCircle size={16} class="spin" />
    <div class="update-run-text">
      <strong>Cek update paket · server {Math.max(run.index, 1)} dari {run.total}</strong>
      <small>
        {run.index === 0
          ? 'Menyiapkan antrean…'
          : run.stopping
            ? `Menghentikan setelah ${run.current} selesai…`
            : `Sedang dicek: ${run.current}`} · satu server sekali jalan, baca-saja
      </small>
    </div>
    <progress max={run.total} value={Math.max(0, run.index - 1)}></progress>
    <button
      class="button secondary small"
      disabled={run.stopping}
      title="Batalkan server yang masih menunggu; server yang sedang dicek dibiarkan selesai"
      onclick={stopUpdateCheck}
    >
      <Square size={12} />{run.stopping ? 'Menghentikan…' : 'Hentikan'}
    </button>
  </div>
{/if}

<div class="host-tools">
  <div class="segmented">
    <button class:active={!byOs} onclick={() => (byOs = false)}>Grup</button>
    <button class:active={byOs} onclick={() => (byOs = true)}>OS</button>
  </div>
  {#if hasTeamHosts}
    <div class="segmented" aria-label="Filter kepemilikan host">
      <button class:active={scopeFilter === 'all'} onclick={() => (scopeFilter = 'all')}>Semua</button>
      <button class:active={scopeFilter === 'personal'} onclick={() => (scopeFilter = 'personal')}>Pribadi</button>
      <button class:active={scopeFilter === 'team'} onclick={() => (scopeFilter = 'team')}>Team</button>
    </div>
  {/if}
  <div class="search-field">
    <Search size={17} />
    <input aria-label="Cari host" bind:value={search} placeholder="Cari host, IP, tag…" />
    {#if search}
      <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (search = '')}><X size={14} /></button>
    {/if}
  </div>
  <button
    class="icon-button"
    aria-label={hidden ? 'Tampilkan alamat' : 'Samarkan alamat'}
    title={hidden ? 'Tampilkan alamat' : 'Samarkan alamat'}
    onclick={() => (hidden = !hidden)}
  >
    {#if hidden}<EyeOff size={17} />{:else}<Eye size={17} />{/if}
  </button>
  <div class="view-switch">
    <button class:active={!listView} class="icon-button" aria-label="Tampilan kartu" onclick={() => (listView = false)}>
      <LayoutGrid size={17} />
    </button>
    <button class:active={listView} class="icon-button" aria-label="Tampilan daftar" onclick={() => (listView = true)}>
      <List size={18} />
    </button>
  </div>
</div>

{#if !filtered.length}
  <div class="empty-state panel">
    <div class="large-icon"><Server size={30} /></div>
    <h2>{hosts.length ? 'Tidak ada host yang cocok' : 'Tambahkan server pertama Anda'}</h2>
    <p>Koneksi, key, dan password tersimpan di vault terenkripsi.</p>
    <button class="button secondary" onclick={oncreate}><Plus size={16} />Host Baru</button>
  </div>
{/if}

{#each groups as g}
  <div class="host-group-heading">
    <button
      class="text-button"
      onclick={() => (collapsed = collapsed.includes(g) ? collapsed.filter(s => s !== g) : [...collapsed, g])}
    >
      <ChevronDown size={14} style={`transform:rotate(${collapsed.includes(g) ? -90 : 0}deg)`} />
      <h3>{g}</h3>
    </button>
    <span>{filtered.filter(item => ((byOs ? item.host.os : item.host.group) || 'Tanpa grup') === g).length}</span>
    <i></i>
  </div>
  {#if !collapsed.includes(g)}
    <div class="host-grid" class:list-view={listView}>
      {#each filtered.filter(item => ((byOs ? item.host.os : item.host.group) || 'Tanpa grup') === g) as item (item.key)}
        {@const host = item.host}
        {@const ub = updateBadge($updateResults[host.id])}
        <article class="host-card" class:host-selected={selected.includes(host.id)} style={`--host-color:${host.color}`}>
          <div class="host-card-top">
            <button class="host-icon" aria-label={`Pilih ${host.label}`} onclick={() => toggle(host.id)}>
              {#if selected.includes(host.id)}<Check size={23} />{:else}<Server size={23} />{/if}
            </button>
            <div class="host-card-title">
              <button
                class="host-title-button"
                onclick={e => (mod(e) ? toggle(host.id) : onedit(host))}
                ondblclick={() => onconnect(host)}
              >
                <h3>{host.label || host.hostname}</h3>
              </button>
              <span style="display:flex;flex-wrap:wrap;align-items:center;gap:4px">
                <span>{host.os || 'SSH'}</span>
                {#if item.teamNames.length > 0}
                  {#each item.teamNames as tName}
                    <strong class="team-pill"><Users size={10} /> {tName}</strong>
                  {/each}
                {:else if item.proposedTeamIds.length > 0}
                  <strong class="team-pill">USULAN</strong>
                {/if}
                {#if ub}
                  <span class={`upd-badge ${ub.tone}`} title={ub.tip}>
                    {#if ub.spinner}<LoaderCircle size={10} class="spin" />{/if}{ub.text}
                  </span>
                {/if}
              </span>
            </div>
            {#if tabs.some(t => item.records.some(r => r.id === t.hostId) && t.state === 'connected')}
              <span class="connection-pip" title="Memiliki sesi aktif"></span>
            {/if}
            <div class="host-menu-wrap">
              <button
                class="icon-button"
                aria-label={`Menu ${host.label || host.hostname}`}
                onclick={() => (menu = menu === host.id ? '' : host.id)}
              >
                <Ellipsis size={18} />
              </button>
              {#if menu === host.id}
                <div class="dropdown-menu">
                  <button
                    onclick={() => {
                      onedit(host);
                      menu = '';
                    }}
                  >
                    <Pencil size={14} />Edit host
                  </button>
                  {#if host.hasPassword}
                    <button
                      onclick={() => {
                        menu = '';
                        revealHost = host;
                        revealMaster = '';
                        revealSecret = '';
                        revealError = '';
                      }}
                    >
                      <Eye size={14} />Lihat password
                    </button>
                  {/if}
                  {#if teams.length > 0}
                    {#if host.teamId}
                      <button onclick={() => void unshareFromTeam(host)}>
                        <Users size={14} />Kembalikan ke pribadi
                      </button>
                    {:else}
                      <button onclick={() => openShareToTeam([host])}>
                        <Users size={14} />Bagikan ke Team…
                      </button>
                    {/if}
                  {/if}
                  <button onclick={() => void checkUpdates(host)}>
                    <PackageCheck size={14} />Cek update paket
                  </button>
                  <button
                    onclick={() => {
                      onduplicate(host);
                      menu = '';
                    }}
                  >
                    <Copy size={14} />Duplikat host
                  </button>
                  <button
                    class="danger-text"
                    onclick={() => {
                      ondelete(host);
                      menu = '';
                    }}
                  >
                    <Trash2 size={14} />Hapus host
                  </button>
                </div>
              {/if}
            </div>
          </div>
          <button class="host-address" onclick={() => onconnect(host)} title="Buka terminal SSH">
            <span>{hidden ? '••••@••••••••' : `${host.username}@${host.hostname}`}</span>
            <small>:{host.port}</small>
          </button>
          <div class="host-tags">
            {#each host.tags.slice(0, 3) as tag}<span>{tag}</span>{/each}
          </div>
          <div class="host-card-bottom">
            <span class="host-auth">
              <KeyRound size={13} />
              {host.auth === 'password' ? 'Password' : host.auth === 'key' ? 'SSH key' : 'SSH agent'}
              {host.jumpHostId ? ' · via jump' : ''}
            </span>
            <button
              class="connect-button"
              aria-label={`Hubungkan ${host.label || host.hostname}`}
              onclick={() => onconnect(host)}
            >
              Connect<ArrowUpRight size={15} />
            </button>
          </div>
        </article>
      {/each}
    </div>
  {/if}
{/each}

{#if selected.length}
  <div class="host-selection">
    <span>{selected.length} host dipilih</span>
    <button
      class="button primary small"
      onclick={() => {
        for (const h of hosts.filter(h => selected.includes(h.id))) onconnect(h);
      }}
    >
      Connect
    </button>
    <button
      class="button secondary small"
      onclick={() => {
        for (const h of hosts.filter(h => selected.includes(h.id))) onduplicate(h);
        selected = [];
      }}
    >
      <Copy size={14} />Duplikat
    </button>
    {#if teams.length > 0}
      <button
        class="button secondary small"
        onclick={() => openShareToTeam(hosts.filter(h => selected.includes(h.id)))}
      >
        <Users size={14} />Bagikan ke Team
      </button>
    {/if}
    <button class="button secondary small" onclick={() => (selected = [])}>Batal</button>
  </div>
{/if}

{#if checkingHost}
  <Modal
    title="Pemeriksaan Pembaruan Paket Linux"
    subtitle={`${checkingHost.label || checkingHost.hostname} (${checkingHost.username}@${checkingHost.hostname})`}
    dismissible={!updateBusy}
    onclose={() => {
      checkingHost = null;
      updateInfo = null;
    }}
  >
    <div class="form-body">
      {#if updateBusy}
        <div class="compact-empty">
          <LoaderCircle size={22} class="spin" />
          <p>Memeriksa antrean paket di server tanpa hak root…</p>
        </div>
      {:else if updateInfo}
        {#if updateInfo.error}
          <div class="inline-error">{updateInfo.error}</div>
        {:else}
          <div class="row-actions">
            <span class="badge neutral">{updateInfo.manager || 'Linux'}</span>
            <span class="badge" class:success={updateInfo.total === 0} class:neutral={updateInfo.total > 0}>
              {updateInfo.total} pembaruan tersedia
            </span>
            {#if updateInfo.security > 0}
              <span class="badge danger"><ShieldAlert size={12} /> {updateInfo.security} pembaruan keamanan</span>
            {/if}
            {#if updateInfo.reboot_required}
              <span class="badge danger">Perlu reboot sistem</span>
            {/if}
          </div>
          {#if updateInfo.stale}
            <p class="field-hint">
              Cache repositori paket sudah cukup lama tidak disegarkan. Jalankan <code>sudo apt update</code> (atau manajer paket terkait) untuk daftar terbaru.
            </p>
          {/if}
          {#if updateInfo.packages.length > 0}
            <pre class="paste-preview">{updateInfo.packages.join('\n')}</pre>
          {:else if updateInfo.total === 0}
            <p class="muted">Seluruh paket pada server ini sudah mutakhir berdasarkan cache saat ini.</p>
          {/if}
        {/if}
      {/if}
    </div>
    <div class="modal-footer">
      <button
        type="button"
        class="button secondary"
        disabled={updateBusy}
        onclick={() => {
          checkingHost = null;
          updateInfo = null;
        }}
      >
        Tutup
      </button>
      {#if checkingHost}
        <button
          type="button"
          class="button primary"
          disabled={updateBusy}
          onclick={() => {
            const h = checkingHost!;
            checkingHost = null;
            updateInfo = null;
            onconnect(h);
          }}
        >
          Buka Terminal SSH<ArrowUpRight size={15} />
        </button>
      {/if}
    </div>
  </Modal>
{/if}

{#if revealHost}
  <Modal
    title="Lihat Password Host"
    subtitle={`${revealHost.label || revealHost.hostname} (${revealHost.username}@${revealHost.hostname}:${revealHost.port})`}
    onclose={closeRevealModal}
  >
    {#if revealSecret}
      <div class="form-body">
        <p class="field-hint">Password akan otomatis disembunyikan dalam 60 detik.</p>
        <div class="row-actions">
          <input style="flex:1;font-family:monospace" type="text" readonly value={revealSecret} />
          <button type="button" class="button primary small" onclick={() => void copySecret(revealSecret)}>
            <Copy size={14} /> Salin
          </button>
        </div>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={closeRevealModal}>Sembunyikan & Tutup</button>
      </div>
    {:else}
      <form onsubmit={submitRevealHost}>
        <div class="form-body">
          <label>
            Masukkan Master Password Vault
            <input
              type="password"
              bind:value={revealMaster}
              required
              placeholder="Master password vault"
              data-initial-focus
            />
          </label>
          {#if revealError}<div class="inline-error">{revealError}</div>{/if}
        </div>
        <div class="modal-footer">
          <button type="button" class="button secondary" onclick={closeRevealModal}>Batal</button>
          <button type="submit" class="button primary" disabled={revealBusy || !revealMaster}>
            <Eye size={14} /> {revealBusy ? 'Memeriksa…' : 'Tampilkan Password'}
          </button>
        </div>
      </form>
    {/if}
  </Modal>
{/if}

{#if shareHosts.length > 0}
  <Modal
    title={shareHosts.length === 1 ? `Bagikan "${shareHosts[0].label || shareHosts[0].hostname}" ke Team` : `Bagikan ${shareHosts.length} Host ke Team`}
    subtitle="Pilih team tujuan. Anggota team akan menerima host ini setelah Sync Team."
    onclose={() => (shareHosts = [])}
  >
    <form onsubmit={submitShareToTeam}>
      <div class="form-body">
        <label>
          Pilih Team Tujuan
          <select bind:value={shareTeamId} required>
            {#each teams as t (t.id)}
              <option value={t.id}>
                {t.name} ({t.role === 'master' ? 'Ketua' : t.role === 'admin' ? 'Admin' : 'Anggota'})
              </option>
            {/each}
          </select>
        </label>
        {#if canManageShareTeam}
          <label class="check-label">
            <input type="checkbox" bind:checked={shareStripSecrets} />
            Bagikan tanpa rahasia (password/key tidak ikut dibagikan ke anggota)
          </label>
        {:else}
          <p class="field-hint">
            Peran Anda di team ini adalah <strong>Anggota</strong>; host akan dikirim sebagai <em>Usulan</em> untuk disetujui Ketua/Admin.
          </p>
        {/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (shareHosts = [])}>Batal</button>
        <button type="submit" class="button primary" disabled={shareBusy || !shareTeamId}>
          <Users size={14} /> {shareBusy ? 'Memproses…' : canManageShareTeam ? 'Bagikan ke Team' : 'Usulkan ke Team'}
        </button>
      </div>
    </form>
  </Modal>
{/if}

<style>
  .update-run {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0 0 14px;
    padding: 8px 10px 8px 12px;
    border: 1px solid color-mix(in srgb, var(--accent) 25%, transparent);
    border-radius: 10px;
    background: color-mix(in srgb, var(--accent) 8%, transparent);
  }
  .update-run :global(.spin) {
    color: var(--accent);
    flex: none;
  }
  .update-run-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.35;
  }
  .update-run-text strong {
    font-size: 12.5px;
  }
  .update-run-text small {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .update-run progress {
    width: 180px;
    flex: none;
    accent-color: var(--accent);
  }
  .upd-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    padding: 3px 6px;
    border-radius: 4px;
    white-space: nowrap;
    --c: #64748b;
    color: var(--c);
    background: color-mix(in srgb, var(--c) 16%, transparent);
  }
  .upd-badge.accent {
    --c: var(--accent);
  }
  .upd-badge.success {
    --c: #22c55e;
  }
  .upd-badge.warning {
    --c: var(--amber);
  }
  .upd-badge.danger {
    --c: var(--red);
  }
</style>
