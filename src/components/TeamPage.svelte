<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    Check,
    Copy,
    Database,
    KeyRound,
    LogOut,
    Plus,
    RefreshCw,
    Search,
    Server,
    Shield,
    Trash2,
    UserPlus,
    Users,
    X,
  } from '@lucide/svelte';
  import Modal from './Modal.svelte';
  import type {
    Host,
    Key,
    Snippet,
    TeamMemberInfo,
    TeamProposalItem,
    TeamSummary,
  } from '../lib/types';
  import { errorText } from '../lib/types';

  let {
    hosts,
    keys,
    snippets,
    onnavigateaccount,
    onrefreshvault,
    onerror,
    onsuccess,
    confirm,
  }: {
    hosts: Host[];
    keys: Key[];
    snippets: Snippet[];
    onnavigateaccount: () => void;
    onrefreshvault: () => Promise<void>;
    onerror: (msg: string) => void;
    onsuccess: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  type AssetKind = 'host' | 'sshkey' | 'snippet' | 'portforward' | 'database';
  type DbConnRow = {
    id: string;
    label: string;
    engine: string;
    host: string;
    port: number;
    database: string;
    team_id?: string | null;
    proposed_team_id?: string | null;
    strip_secrets?: boolean;
  };
  type ForwardRow = {
    id: string;
    label: string;
    kind: string;
    bind_port: number;
    dest_host: string;
    dest_port: number;
    team_id?: string | null;
    proposed_team_id?: string | null;
  };

  let cloudConnected = $state(false);
  let cloudLogin = $state('');
  let cloudServer = $state('');
  let teams = $state<TeamSummary[]>([]);
  let selectedTeamId = $state('');
  let members = $state<TeamMemberInfo[]>([]);
  let proposals = $state<TeamProposalItem[]>([]);
  let dbConns = $state<DbConnRow[]>([]);
  let forwards = $state<ForwardRow[]>([]);
  let tab = $state<'assets' | 'members' | 'proposals'>('assets');
  let busy = $state(false);

  let assetSearch = $state('');
  let assetKind = $state<'all' | AssetKind>('all');
  let assetScope = $state<'all' | 'team' | 'personal'>('all');

  let dialog = $state<'create' | 'join' | 'invite' | 'add-assets' | null>(null);
  let newTeamName = $state('');
  let joinCode = $state('');
  let inviteLogin = $state('');
  let generatedInvite = $state<{ code: string; target: string } | null>(null);

  // Pilihan massal untuk modal "Tambah Aset ke Team"
  let pickerSearch = $state('');
  let pickerKind = $state<'all' | AssetKind>('all');
  let pickerSelected = $state<string[]>([]); // format `${kind}:${id}`
  let pickerStripSecrets = $state(false);

  const activeTeam = $derived(teams.find(t => t.id === selectedTeamId) ?? null);
  const canManage = $derived(activeTeam ? ['master', 'admin'].includes(activeTeam.role) : false);

  interface UnifiedAsset {
    key: string;
    kind: AssetKind;
    kindLabel: string;
    id: string;
    label: string;
    detail: string;
    teamId: string | null;
    proposedTeamId: string | null;
    stripSecrets: boolean;
    supportsStrip: boolean;
  }

  const allAssets = $derived.by<UnifiedAsset[]>(() => {
    const out: UnifiedAsset[] = [];
    for (const h of hosts) {
      out.push({
        key: `host:${h.id}`,
        kind: 'host',
        kindLabel: 'Host SSH',
        id: h.id,
        label: h.label || h.hostname,
        detail: `${h.username}@${h.hostname}:${h.port}`,
        teamId: h.teamId ?? null,
        proposedTeamId: h.proposedTeamId ?? null,
        stripSecrets: !!h.stripSecrets,
        supportsStrip: true,
      });
    }
    for (const d of dbConns) {
      out.push({
        key: `database:${d.id}`,
        kind: 'database',
        kindLabel: 'Database',
        id: d.id,
        label: d.label || d.host,
        detail: `${(d.engine || 'db').toUpperCase()} · ${d.host}:${d.port}${d.database ? '/' + d.database : ''}`,
        teamId: d.team_id ?? null,
        proposedTeamId: d.proposed_team_id ?? null,
        stripSecrets: !!d.strip_secrets,
        supportsStrip: true,
      });
    }
    for (const k of keys) {
      out.push({
        key: `sshkey:${k.id}`,
        kind: 'sshkey',
        kindLabel: 'SSH Key',
        id: k.id,
        label: k.label,
        detail: k.fingerprint || k.keyType,
        teamId: k.teamId ?? null,
        proposedTeamId: k.proposedTeamId ?? null,
        stripSecrets: false,
        supportsStrip: false,
      });
    }
    for (const s of snippets) {
      out.push({
        key: `snippet:${s.id}`,
        kind: 'snippet',
        kindLabel: 'Snippet',
        id: s.id,
        label: s.label,
        detail: (s.command || '').slice(0, 60),
        teamId: s.team_id ?? null,
        proposedTeamId: s.proposed_team_id ?? null,
        stripSecrets: false,
        supportsStrip: false,
      });
    }
    for (const f of forwards) {
      out.push({
        key: `portforward:${f.id}`,
        kind: 'portforward',
        kindLabel: 'Port Forward',
        id: f.id,
        label: f.label || `:${f.bind_port}`,
        detail: `${(f.kind || 'local').toUpperCase()} :${f.bind_port}${f.dest_host ? ` → ${f.dest_host}:${f.dest_port}` : ''}`,
        teamId: f.team_id ?? null,
        proposedTeamId: f.proposed_team_id ?? null,
        stripSecrets: false,
        supportsStrip: false,
      });
    }
    return out;
  });

  const visibleAssets = $derived.by(() => {
    if (!activeTeam) return [];
    const q = assetSearch.trim().toLowerCase();
    return allAssets.filter(a => {
      if (a.teamId && a.teamId !== activeTeam.id) return false;
      if (assetKind !== 'all' && a.kind !== assetKind) return false;
      const inTeam = a.teamId === activeTeam.id || a.proposedTeamId === activeTeam.id;
      if (assetScope === 'team' && !inTeam) return false;
      if (assetScope === 'personal' && inTeam) return false;
      if (q && !`${a.kindLabel} ${a.label} ${a.detail}`.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  const personalCandidates = $derived.by(() => {
    if (!activeTeam) return [];
    const q = pickerSearch.trim().toLowerCase();
    return allAssets.filter(a => {
      if (a.teamId || a.proposedTeamId === activeTeam.id) return false;
      if (pickerKind !== 'all' && a.kind !== pickerKind) return false;
      if (q && !`${a.kindLabel} ${a.label} ${a.detail}`.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  async function copyText(text: string, msg: string) {
    try {
      await invoke('clipboard_write', { text });
      onsuccess(msg);
    } catch {
      try {
        await navigator.clipboard.writeText(text);
        onsuccess(msg);
      } catch (e) {
        onerror(errorText(e));
      }
    }
  }

  async function loadAll() {
    try {
      const st = await invoke<{
        nextcloudConnected: boolean;
        login?: string;
        displayName?: string;
        email?: string;
        server?: string;
      }>('cloud_status');
      cloudConnected = !!st.nextcloudConnected;
      cloudLogin = st.displayName || st.email || st.login || '';
      cloudServer = st.server || '';
      teams = await invoke<TeamSummary[]>('teams_list');
      const [dbList, fwdResp] = await Promise.all([
        invoke<DbConnRow[]>('db_connections').catch(() => [] as DbConnRow[]),
        invoke<{ rules?: ForwardRow[] }>('forwards_list').catch(() => ({ rules: [] as ForwardRow[] })),
      ]);
      dbConns = Array.isArray(dbList) ? dbList : [];
      forwards = Array.isArray(fwdResp?.rules) ? fwdResp.rules : [];
      if (teams.length && !teams.some(t => t.id === selectedTeamId)) {
        selectedTeamId = teams[0].id;
      }
      if (selectedTeamId) {
        await loadTeamDetail(selectedTeamId);
      } else {
        members = [];
        proposals = [];
      }
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function loadTeamDetail(teamId: string) {
    try {
      [members, proposals] = await Promise.all([
        invoke<TeamMemberInfo[]>('team_members', { teamId }),
        invoke<TeamProposalItem[]>('team_proposals', { teamId }),
      ]);
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function syncTeams() {
    busy = true;
    try {
      const rep = await invoke<{
        localChanged?: boolean;
        newProposals?: number;
        membersActivated?: number;
        warnings?: string[];
      }>('team_sync_all');
      await onrefreshvault();
      await loadAll();
      onsuccess(
        rep.warnings?.length
          ? `Sinkronisasi team selesai dengan catatan: ${rep.warnings.join('; ')}`
          : `Sinkronisasi team selesai.`
      );
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function createTeam(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const created = await invoke<TeamSummary>('team_create', { name: newTeamName.trim() });
      dialog = null;
      newTeamName = '';
      selectedTeamId = created.id;
      await onrefreshvault();
      await loadAll();
      onsuccess(`Team "${created.name}" berhasil dibuat.`);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function joinTeam(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const joined = await invoke<TeamSummary>('team_join', { inviteCode: joinCode.trim() });
      dialog = null;
      joinCode = '';
      selectedTeamId = joined.id;
      await onrefreshvault();
      await loadAll();
      onsuccess(`Berhasil bergabung ke team "${joined.name}".`);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function inviteMember(e: SubmitEvent) {
    e.preventDefault();
    if (!activeTeam) return;
    busy = true;
    try {
      const res = await invoke<{ inviteCode: string; shareCreated: boolean }>('team_invite', {
        teamId: activeTeam.id,
        memberLogin: inviteLogin.trim(),
      });
      generatedInvite = { code: res.inviteCode, target: inviteLogin.trim() };
      inviteLogin = '';
      await loadTeamDetail(activeTeam.id);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function changeRole(m: TeamMemberInfo, role: 'admin' | 'member') {
    if (!activeTeam) return;
    try {
      await invoke('team_set_member_role', {
        teamId: activeTeam.id,
        memberLogin: m.login,
        role,
      });
      await loadTeamDetail(activeTeam.id);
      onsuccess(`Peran ${m.displayName || m.login} diperbarui ke ${role.toUpperCase()}.`);
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function removeMember(m: TeamMemberInfo) {
    if (!activeTeam) return;
    if (
      !(await confirm(
        'Keluarkan anggota & rotasi kunci team?',
        `${m.displayName || m.login} akan dicabut aksesnya dan kunci enkripsi team dirotasi ke epoch berikutnya.`
      ))
    )
      return;
    busy = true;
    try {
      const creds = await invoke<string[]>('team_remove_member', {
        teamId: activeTeam.id,
        memberLogin: m.login,
      });
      await loadAll();
      onsuccess(
        creds.length
          ? `Anggota dikeluarkan. Pertimbangkan merotasi kredensial server: ${creds.join(', ')}`
          : 'Anggota berhasil dikeluarkan dan kunci team telah dirotasi.'
      );
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function setScope(
    kind: AssetKind,
    recordId: string,
    shareToTeam: boolean,
    stripSecrets = false
  ) {
    if (!activeTeam) return;
    try {
      await invoke('team_set_record_scope', {
        kind,
        recordId,
        teamId: shareToTeam && canManage ? activeTeam.id : null,
        proposedTeamId: shareToTeam && !canManage ? activeTeam.id : null,
        stripSecrets,
      });
      await invoke('team_sync_all').catch(() => {});
      await onrefreshvault();
      await loadAll();
      onsuccess(shareToTeam ? 'Item dibagikan/diusulkan ke team dan disinkronkan.' : 'Item dikembalikan ke pribadi dan disinkronkan.');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function addSelectedToTeam(e: SubmitEvent) {
    e.preventDefault();
    if (!activeTeam || !pickerSelected.length) return;
    busy = true;
    try {
      let count = 0;
      for (const key of pickerSelected) {
        const idx = key.indexOf(':');
        const kind = key.slice(0, idx) as AssetKind;
        const recordId = key.slice(idx + 1);
        await invoke('team_set_record_scope', {
          kind,
          recordId,
          teamId: canManage ? activeTeam.id : null,
          proposedTeamId: !canManage ? activeTeam.id : null,
          stripSecrets: canManage && pickerStripSecrets && (kind === 'host' || kind === 'database'),
        });
        count += 1;
      }
      pickerSelected = [];
      dialog = null;
      await invoke('team_sync_all').catch(() => {});
      await onrefreshvault();
      await loadAll();
      onsuccess(
        canManage
          ? `${count} aset ditambahkan ke team "${activeTeam.name}" dan disinkronkan.`
          : `${count} aset diusulkan ke team "${activeTeam.name}" dan disinkronkan.`
      );
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  function togglePickerItem(key: string) {
    pickerSelected = pickerSelected.includes(key)
      ? pickerSelected.filter(k => k !== key)
      : [...pickerSelected, key];
  }

  async function duplicatePersonal(kind: AssetKind, recordId: string) {
    try {
      await invoke('team_duplicate_as_personal', { kind, recordId });
      await onrefreshvault();
      await loadAll();
      onsuccess('Salinan pribadi berhasil dibuat.');
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function decideProposal(
    p: TeamProposalItem,
    decision: 'integrated' | 'keepmember',
    stripSecrets = false
  ) {
    if (!activeTeam) return;
    try {
      await invoke('team_decide_proposal', {
        teamId: activeTeam.id,
        memberLogin: p.memberLogin,
        kind: p.kind,
        recordId: p.recordId,
        decision,
        stripSecrets,
      });
      await onrefreshvault();
      await loadTeamDetail(activeTeam.id);
      onsuccess(
        decision === 'integrated'
          ? 'Usulan diintegrasikan ke aset team.'
          : 'Usulan ditandai tetap milik anggota.'
      );
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function leaveOrDissolve() {
    if (!activeTeam) return;
    if (activeTeam.role === 'master') {
      if (
        !(await confirm(
          'Bubarkan Team?',
          `Team "${activeTeam.name}" akan dibubarkan di Nextcloud. Aset di perangkat Anda dikembalikan menjadi aset pribadi.`
        ))
      )
        return;
      busy = true;
      try {
        await invoke('team_dissolve', { teamId: activeTeam.id, deleteAssets: false });
        selectedTeamId = '';
        await onrefreshvault();
        await loadAll();
        onsuccess('Team telah dibubarkan.');
      } catch (e) {
        onerror(errorText(e));
      } finally {
        busy = false;
      }
    } else {
      if (
        !(await confirm(
          'Keluar dari Team?',
          `Seluruh data milik team "${activeTeam.name}" akan dihapus dari perangkat ini, sedangkan data pribadi Anda tetap aman.`
        ))
      )
        return;
      busy = true;
      try {
        await invoke('team_leave', { teamId: activeTeam.id });
        selectedTeamId = '';
        await onrefreshvault();
        await loadAll();
        onsuccess('Anda telah keluar dari team.');
      } catch (e) {
        onerror(errorText(e));
      } finally {
        busy = false;
      }
    }
  }
</script>

<div class="page-heading">
  <div>
    <div class="eyebrow">KOLABORASI TERENKRIPSI END-TO-END</div>
    <h1>Team (GoCloud / Nextcloud)</h1>
    <p>
      Berbagi host, SSH key, dan snippet dengan tanda tangan Ed25519 + enkripsi X25519/XChaCha20-Poly1305.
      Fingerprint server (<code>known_hosts</code>) tetap diverifikasi masing-masing perangkat.
    </p>
  </div>
  <div class="row-actions">
    <button class="button secondary" disabled={!cloudConnected || busy} onclick={syncTeams}>
      <RefreshCw size={15} class={busy ? 'spin' : ''} /> Sync Team
    </button>
    <button
      class="button secondary"
      disabled={!cloudConnected || busy}
      onclick={() => {
        joinCode = '';
        dialog = 'join';
      }}
    >
      Gabung Team
    </button>
    <button
      class="button primary"
      disabled={!cloudConnected || busy}
      onclick={() => {
        newTeamName = '';
        dialog = 'create';
      }}
    >
      <Plus size={16} /> Buat Team
    </button>
  </div>
</div>

{#if !cloudConnected}
  <div class="empty-state panel">
    <div class="large-icon"><Users size={30} /></div>
    <h2>Hubungkan GoCloud / Nextcloud Terlebih Dahulu</h2>
    <p>
      Fitur Team memakai OCS Share & WebDAV pada akun GoCloud/Nextcloud Anda tanpa server perantara pihak ketiga.
    </p>
    <button class="button primary" onclick={onnavigateaccount}>Buka Halaman Akun</button>
  </div>
{:else if !teams.length}
  <div class="empty-state panel">
    <div class="large-icon"><Users size={30} /></div>
    <h2>Belum Ada Team Aktif</h2>
    <p>
      Terhubung sebagai <strong>{cloudLogin}</strong> ({cloudServer}). Buat team baru sebagai Ketua atau masukkan kode undangan dari Ketua/Admin.
    </p>
    <div class="row-actions">
      <button class="button secondary" onclick={() => (dialog = 'join')}>Masukkan Kode Undangan</button>
      <button class="button primary" onclick={() => (dialog = 'create')}>
        <Plus size={16} /> Buat Team Pertama
      </button>
    </div>
  </div>
{:else}
  <div class="team-selector-bar">
    {#each teams as t (t.id)}
      <button
        class="panel team-pill"
        class:active={t.id === selectedTeamId}
        onclick={() => {
          selectedTeamId = t.id;
          void loadTeamDetail(t.id);
        }}
      >
        <strong>{t.name}</strong>
        <span class="badge neutral">
          {t.role === 'master' ? 'Ketua' : t.role === 'admin' ? 'Admin' : 'Anggota'} · Epoch {t.epoch ?? 1}
        </span>
      </button>
    {/each}
  </div>

  {#if activeTeam}
    <div class="panel team-summary-banner">
      <div>
        <h3>{activeTeam.name}</h3>
        <small>
          Ketua: <strong>{activeTeam.masterDisplay || activeTeam.masterLogin}</strong> · Server:
          <code>{activeTeam.server}</code> · {activeTeam.memberCount} anggota
        </small>
      </div>
      <div class="row-actions">
        <button
          class="button small primary"
          onclick={() => {
            pickerSearch = '';
            pickerKind = 'all';
            pickerSelected = [];
            pickerStripSecrets = false;
            dialog = 'add-assets';
          }}
        >
          <Plus size={14} /> {canManage ? 'Tambah Aset ke Team' : 'Usulkan Aset ke Team'}
        </button>
        {#if canManage}
          <button
            class="button small secondary"
            onclick={() => {
              inviteLogin = '';
              generatedInvite = null;
              dialog = 'invite';
            }}
          >
            <UserPlus size={14} /> Undang Anggota
          </button>
        {/if}
        <button class="button small secondary danger-text" onclick={leaveOrDissolve}>
          <LogOut size={14} /> {activeTeam.role === 'master' ? 'Bubarkan Team' : 'Keluar Team'}
        </button>
      </div>
    </div>

    <div class="page-tabs">
      <button class:active={tab === 'assets'} onclick={() => (tab = 'assets')}>
        <Server size={15} /> Aset Team & Pribadi <span>{visibleAssets.length}</span>
      </button>
      <button class:active={tab === 'members'} onclick={() => (tab = 'members')}>
        <Users size={15} /> Anggota <span>{members.length + (members.some(m => m.role === 'master') ? 0 : 1)}</span>
      </button>
      {#if canManage}
        <button class:active={tab === 'proposals'} onclick={() => (tab = 'proposals')}>
          <Shield size={15} /> Usulan Anggota <span>{proposals.length}</span>
        </button>
      {/if}
    </div>

    {#if tab === 'assets'}
      <div class="host-tools" style="margin-bottom:10px">
        <div class="search-field" style="flex:1;min-width:200px">
          <Search size={15} />
          <input bind:value={assetSearch} placeholder="Cari host, database, key, snippet, port forward…" />
          {#if assetSearch}
            <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (assetSearch = '')}><X size={13} /></button>
          {/if}
        </div>
        <select bind:value={assetKind} aria-label="Filter jenis aset" style="width:auto">
          <option value="all">Semua Jenis</option>
          <option value="host">Host SSH</option>
          <option value="database">Database</option>
          <option value="sshkey">SSH Key</option>
          <option value="snippet">Snippet</option>
          <option value="portforward">Port Forward</option>
        </select>
        <div class="segmented" aria-label="Filter status aset">
          <button class:active={assetScope === 'all'} onclick={() => (assetScope = 'all')}>Semua</button>
          <button class:active={assetScope === 'team'} onclick={() => (assetScope = 'team')}>Di Team</button>
          <button class:active={assetScope === 'personal'} onclick={() => (assetScope = 'personal')}>Pribadi</button>
        </div>
      </div>
      <div class="panel table-panel">
        {#if !visibleAssets.length}
          <div class="compact-empty">
            <Database size={22} />
            <p>Tidak ada aset yang cocok dengan filter ini.</p>
          </div>
        {:else}
          <table>
            <thead>
              <tr>
                <th>Jenis</th>
                <th>Nama Item</th>
                <th>Status Kepemilikan</th>
                <th>Aksi Team</th>
              </tr>
            </thead>
            <tbody>
              {#each visibleAssets as item (item.key)}
                <tr>
                  <td><span class="badge neutral">{item.kindLabel}</span></td>
                  <td>
                    <strong>{item.label}</strong>
                    {#if item.detail}<small class="muted"> · {item.detail}</small>{/if}
                  </td>
                  <td>
                    {#if item.teamId === activeTeam.id}
                      <span class="badge success">TEAM{item.stripSecrets ? ' (Tanpa Rahasia)' : ''}</span>
                    {:else if item.proposedTeamId === activeTeam.id}
                      <span class="badge neutral">Diusulkan ke Team</span>
                    {:else}
                      <span class="badge neutral">Pribadi</span>
                    {/if}
                  </td>
                  <td>
                    <div class="row-actions">
                      {#if item.teamId === activeTeam.id}
                        {#if canManage}
                          <button
                            class="button small secondary"
                            onclick={() => setScope(item.kind, item.id, false)}
                          >
                            Kembalikan Pribadi
                          </button>
                        {:else}
                          <button
                            class="button small secondary"
                            onclick={() => duplicatePersonal(item.kind, item.id)}
                          >
                            <Copy size={13} /> Duplikat Pribadi
                          </button>
                        {/if}
                      {:else}
                        <button
                          class="button small secondary"
                          onclick={() => setScope(item.kind, item.id, true, false)}
                        >
                          {canManage ? 'Bagikan ke Team' : 'Usulkan ke Team'}
                        </button>
                        {#if canManage && item.supportsStrip}
                          <button
                            class="button small secondary"
                            title="Bagikan tanpa menyertakan password/kredensial"
                            onclick={() => setScope(item.kind, item.id, true, true)}
                          >
                            Tanpa Rahasia
                          </button>
                        {/if}
                      {/if}
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {:else if tab === 'members'}
      <div class="panel table-panel">
        <table>
          <thead>
            <tr>
              <th>Nama / Akun Nextcloud</th>
              <th>Peran</th>
              <th>Status</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#if !members.some(m => m.role === 'master' || m.login.toLowerCase() === activeTeam.masterLogin.toLowerCase())}
              <tr>
                <td>
                  <strong>{activeTeam.masterDisplay || activeTeam.masterLogin}</strong>
                  <div><code>{activeTeam.masterLogin}</code></div>
                </td>
                <td><span class="badge neutral">Ketua</span></td>
                <td><span class="badge success">Aktif</span></td>
                <td></td>
              </tr>
            {/if}
            {#each members as m (m.login)}
              <tr>
                <td>
                  <strong>{m.displayName || m.email || m.login}</strong>
                  {#if m.email && m.displayName !== m.email}
                    <small class="muted"> · {m.email}</small>
                  {/if}
                  <div><code>{m.login}</code></div>
                </td>
                <td>
                  <span class="badge neutral">
                    {m.role === 'master' ? 'Ketua' : m.role === 'admin' ? 'Admin' : 'Anggota'}
                  </span>
                </td>
                <td>
                  <span class="badge" class:success={m.status === 'active'}>
                    {m.status === 'active'
                      ? 'Aktif'
                      : m.status === 'pending'
                        ? 'Menunggu Gabung'
                        : 'Dikeluarkan'}
                  </span>
                </td>
                <td>
                  <div class="row-actions">
                    {#if activeTeam.role === 'master' && m.status === 'active' && m.role !== 'master'}
                      <button
                        class="button small secondary"
                        onclick={() => changeRole(m, m.role === 'admin' ? 'member' : 'admin')}
                      >
                        {m.role === 'admin' ? 'Jadikan Anggota' : 'Jadikan Admin'}
                      </button>
                    {/if}
                    {#if canManage && m.role !== 'master' && !(activeTeam.role === 'admin' && m.role === 'admin') && m.status !== 'removed'}
                      <button
                        class="icon-button danger-text"
                        aria-label="Keluarkan anggota"
                        onclick={() => removeMember(m)}
                      >
                        <Trash2 size={15} />
                      </button>
                    {/if}
                  </div>
                </td>
              </tr>
            {/each}
            {#if !members.length}
              <tr>
                <td colspan="4" class="muted" style="text-align:center;padding:16px">
                  Belum ada anggota lain yang terdaftar di perangkat ini. Klik <strong>Sync Team</strong> untuk menarik daftar terbaru dari Nextcloud, atau klik <strong>Undang Anggota</strong>.
                </td>
              </tr>
            {/if}
          </tbody>
        </table>
      </div>
    {:else if tab === 'proposals'}
      <div class="panel table-panel">
        {#if !proposals.length}
          <div class="compact-empty">
            <Check size={24} />
            <p>Belum ada usulan aset baru dari anggota team.</p>
          </div>
        {:else}
          <table>
            <thead>
              <tr>
                <th>Pengusul</th>
                <th>Jenis</th>
                <th>Ringkasan Item</th>
                <th>Status</th>
                <th>Keputusan</th>
              </tr>
            </thead>
            <tbody>
              {#each proposals as p (`${p.memberLogin}:${p.recordId}`)}
                <tr>
                  <td><strong>{p.memberDisplay || p.memberLogin}</strong></td>
                  <td>{p.kind.toUpperCase()}</td>
                  <td><strong>{p.label}</strong> <div><small class="muted">{p.summary}</small></div></td>
                  <td><span class="badge neutral">{p.decision}</span></td>
                  <td>
                    <div class="row-actions">
                      <button
                        class="button small primary"
                        onclick={() => decideProposal(p, 'integrated', false)}
                      >
                        Integrasikan ke Team
                      </button>
                      <button
                        class="button small secondary"
                        onclick={() => decideProposal(p, 'keepmember', false)}
                      >
                        Biarkan Milik Anggota
                      </button>
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {/if}
  {/if}
{/if}

{#if dialog === 'create'}
  <Modal
    title="Buat Team Baru"
    subtitle="Akun GoCloud/Nextcloud Anda menjadi Ketua (Master) pemegang kunci utama team."
    onclose={() => (dialog = null)}
  >
    <form onsubmit={createTeam}>
      <div class="form-body">
        <label>
          Nama Team
          <input
            bind:value={newTeamName}
            required
            maxlength="80"
            placeholder="Contoh: Tim Infrastruktur & CSIRT"
            data-initial-focus
          />
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (dialog = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={busy}>Buat Team</button>
      </div>
    </form>
  </Modal>
{/if}

{#if dialog === 'join'}
  <Modal
    title="Gabung ke Team"
    subtitle="Masukkan kode undangan terenkripsi yang diberikan oleh Ketua atau Admin Team."
    onclose={() => (dialog = null)}
  >
    <form onsubmit={joinTeam}>
      <div class="form-body">
        <label>
          Kode Undangan Team
          <textarea
            bind:value={joinCode}
            required
            rows="3"
            class="code-input"
            placeholder="Tempel kode undangan GoShell Team di sini…"
            data-initial-focus
          ></textarea>
        </label>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (dialog = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={busy}>Gabung Sekarang</button>
      </div>
    </form>
  </Modal>
{/if}

{#if dialog === 'invite'}
  <Modal
    title="Undang Anggota ke Team"
    subtitle="Masukkan username login Nextcloud calon anggota pada server yang sama."
    onclose={() => {
      dialog = null;
      generatedInvite = null;
    }}
  >
    {#if generatedInvite}
      <div class="form-body">
        <div class="notice">
          <KeyRound size={18} />
          <div>
            <strong>Kode undangan untuk {generatedInvite.target} siap dikirim</strong>
            <span>Kirimkan kode ini melalui jalur pesan aman (Signal/Matrix/chat internal).</span>
          </div>
        </div>
        <pre class="paste-preview">{generatedInvite.code}</pre>
      </div>
      <div class="modal-footer">
        <button
          class="button secondary"
          onclick={() => void copyText(generatedInvite!.code, 'Kode undangan disalin.')}
        >
          <Copy size={14} /> Salin Kode
        </button>
        <button
          class="button primary"
          onclick={() => {
            dialog = null;
            generatedInvite = null;
          }}
        >
          Selesai
        </button>
      </div>
    {:else}
      <form onsubmit={inviteMember}>
        <div class="form-body">
          <label>
            Username Login Nextcloud Anggota
            <input
              bind:value={inviteLogin}
              required
              placeholder="Contoh: budi.santoso"
              data-initial-focus
            />
          </label>
        </div>
        <div class="modal-footer">
          <button type="button" class="button secondary" onclick={() => (dialog = null)}>
            Batal
          </button>
          <button type="submit" class="button primary" disabled={busy}>Buat Kode Undangan</button>
        </div>
      </form>
    {/if}
  </Modal>
{/if}

{#if dialog === 'add-assets' && activeTeam}
  <Modal
    title={canManage ? `Tambah Aset ke "${activeTeam.name}"` : `Usulkan Aset ke "${activeTeam.name}"`}
    subtitle="Pilih Host SSH, Database, SSH Key, Snippet, atau Port Forward pribadi yang ingin dibagikan."
    onclose={() => (dialog = null)}
  >
    <form onsubmit={addSelectedToTeam}>
      <div class="form-body">
        <div class="row-actions" style="flex-wrap:wrap">
          <div class="search-field" style="flex:1;min-width:180px">
            <Search size={14} />
            <input bind:value={pickerSearch} placeholder="Cari aset pribadi…" data-initial-focus />
          </div>
          <select bind:value={pickerKind} aria-label="Filter jenis" style="width:auto">
            <option value="all">Semua</option>
            <option value="host">Host SSH</option>
            <option value="database">Database</option>
            <option value="sshkey">SSH Key</option>
            <option value="snippet">Snippet</option>
            <option value="portforward">Port Forward</option>
          </select>
        </div>

        <div class="team-picker-list">
          {#if !personalCandidates.length}
            <p class="muted" style="padding:12px;margin:0">Tidak ada aset pribadi lain yang tersedia untuk dipilih.</p>
          {:else}
            {#each personalCandidates as c (c.key)}
              <label class="team-picker-row">
                <input
                  type="checkbox"
                  checked={pickerSelected.includes(c.key)}
                  onchange={() => togglePickerItem(c.key)}
                />
                <span class="badge neutral">{c.kindLabel}</span>
                <div class="team-picker-info">
                  <strong>{c.label}</strong>
                  {#if c.detail}<small class="muted">{c.detail}</small>{/if}
                </div>
              </label>
            {/each}
          {/if}
        </div>

        {#if canManage}
          <label class="check-label">
            <input type="checkbox" bind:checked={pickerStripSecrets} />
            Bagikan tanpa rahasia (password Host SSH & Database tidak ikut dibagikan)
          </label>
        {/if}
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (dialog = null)}>Batal</button>
        <button type="submit" class="button primary" disabled={busy || !pickerSelected.length}>
          <Plus size={14} />
          {canManage ? `Tambahkan (${pickerSelected.length})` : `Usulkan (${pickerSelected.length})`}
        </button>
      </div>
    </form>
  </Modal>
{/if}

<style>
  .team-picker-list {
    max-height: 290px;
    overflow-y: auto;
    border: 1px solid rgba(255, 255, 255, 0.1);
    border-radius: 10px;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .team-picker-row {
    display: flex;
    flex-direction: row !important;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 8px;
    cursor: pointer;
  }
  .team-picker-row:hover {
    background: rgba(255, 255, 255, 0.05);
  }
  .team-picker-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .team-picker-info small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .team-selector-bar {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    margin-bottom: 12px;
  }
  .team-pill {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    cursor: pointer;
    border: 1px solid rgba(255, 255, 255, 0.08);
  }
  .team-pill.active {
    border-color: var(--accent, #3fd0b4);
  }
  .team-summary-banner {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 14px 16px;
    margin-bottom: 12px;
    gap: 12px;
    flex-wrap: wrap;
  }
  .team-summary-banner h3 {
    margin: 0 0 4px 0;
  }
</style>
