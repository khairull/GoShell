<script lang="ts">
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    AlertTriangle,
    Check,
    Copy,
    Database,
    KeyRound,
    LayoutDashboard,
    LogOut,
    Plus,
    RefreshCw,
    Search,
    Server,
    Settings2,
    Shield,
    ShieldAlert,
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
  import TeamSyncSetting from './TeamSyncSetting.svelte';
  import {
    forgetTeam,
    markTeamDirty,
    onTeamData,
    sendTeamChanges,
    syncTeamsNow,
    teamManualReset,
    teamSync,
  } from '../lib/teamSync';
  import { sentText, teamFailure } from '../lib/teamSyncPlan';
  import { teamSummaryText } from '../lib/teamSyncPlan';

  let {
    hosts,
    keys,
    snippets,
    onnavigateaccount,
    onrefreshvault,
    onteamdetails,
    onerror,
    onsuccess,
    confirm,
  }: {
    hosts: Host[];
    keys: Key[];
    snippets: Snippet[];
    onnavigateaccount: () => void;
    onrefreshvault: () => Promise<void>;
    onteamdetails: () => void;
    onerror: (msg: string) => void;
    onsuccess: (msg: string) => void;
    confirm: (title: string, message: string) => Promise<boolean>;
  } = $props();

  type AssetKind = 'host' | 'sshkey' | 'snippet' | 'portforward' | 'database';
  type TeamTab = 'summary' | 'assets' | 'members' | 'proposals' | 'settings';
  type DbConnRow = {
    id: string;
    label: string;
    engine: string;
    host: string;
    port: number;
    database: string;
    has_password?: boolean;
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
  let tab = $state<TeamTab>('summary');
  let busy = $state(false);
  let lastSyncedAt = $state<number>(0);

  // Filter tab Aset
  let assetSearch = $state('');
  let assetKind = $state<'all' | AssetKind>('all');
  let assetScope = $state<'all' | 'team' | 'personal' | 'secrets'>('all');
  let selectedAssetKeys = $state<string[]>([]);

  // Filter tab Anggota & Usulan
  let memberSearch = $state('');
  let proposalMemberFilter = $state('all');

  let dialog = $state<'create' | 'join' | 'invite' | 'add-assets' | null>(null);
  let newTeamName = $state('');
  let joinCode = $state('');
  let inviteLogin = $state('');
  let generatedInvite = $state<{ code: string; target: string } | null>(null);

  // Pilihan massal untuk modal "Tambah Aset ke Team"
  let pickerSearch = $state('');
  let pickerKind = $state<'all' | AssetKind>('all');
  let pickerSelected = $state<string[]>([]);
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
    hasSecret: boolean;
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
        hasSecret: !!h.hasPassword,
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
        hasSecret: !!d.has_password,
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
        hasSecret: true,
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
        hasSecret: false,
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
        hasSecret: false,
      });
    }
    return out;
  });

  const teamOwnedAssets = $derived.by(() =>
    activeTeam ? allAssets.filter(a => a.teamId === activeTeam.id) : []
  );
  const assetsWithSecretsCount = $derived(
    teamOwnedAssets.filter(a => a.hasSecret && !a.stripSecrets).length
  );

  const visibleAssets = $derived.by(() => {
    if (!activeTeam) return [];
    const q = assetSearch.trim().toLowerCase();
    return allAssets.filter(a => {
      if (a.teamId && a.teamId !== activeTeam.id) return false;
      if (assetKind !== 'all' && a.kind !== assetKind) return false;
      const inTeam = a.teamId === activeTeam.id || a.proposedTeamId === activeTeam.id;
      if (assetScope === 'team' && !inTeam) return false;
      if (assetScope === 'personal' && inTeam) return false;
      if (assetScope === 'secrets' && (!inTeam || !a.hasSecret || a.stripSecrets)) return false;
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

  const activeMembers = $derived.by(() => {
    const q = memberSearch.trim().toLowerCase();
    return members.filter(m => {
      if (m.status === 'pending') return false;
      if (!q) return true;
      return `${m.displayName} ${m.email} ${m.login}`.toLowerCase().includes(q);
    });
  });

  const pendingInvites = $derived(members.filter(m => m.status === 'pending'));

  const proposalMembers = $derived(
    [...new Set(proposals.map(p => p.memberLogin))].sort()
  );

  const filteredProposals = $derived(
    proposals.filter(p => proposalMemberFilter === 'all' || p.memberLogin === proposalMemberFilter)
  );

  const pendingProposalsList = $derived(
    proposals.filter(p => p.decision === 'pending')
  );

  function formatSyncLabel(ts: number): string {
    if (!ts) return 'Belum disinkronkan di sesi ini';
    const sec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
    if (sec < 10) return 'Tersinkron baru saja';
    if (sec < 60) return `Tersinkron ${sec} dtk lalu`;
    const min = Math.floor(sec / 60);
    if (min < 60) return `Tersinkron ${min} mnt lalu`;
    return `Tersinkron ${new Date(ts).toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' })}`;
  }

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
      selectedAssetKeys = [];
      if (!canManage && tab === 'proposals') tab = 'summary';
    } catch (e) {
      onerror(errorText(e));
    }
  }

  onMount(() => {
    try {
      lastSyncedAt = Number(localStorage.getItem('goshell-linux-team-last-sync') || 0);
    } catch {}
    void loadAll();
    return onTeamData(() => void loadAll());
  });

  function markSynced() {
    lastSyncedAt = Date.now();
    try {
      localStorage.setItem('goshell-linux-team-last-sync', String(lastSyncedAt));
    } catch {}
  }

  async function syncTeams() {
    busy = true;
    try {
      teamManualReset();
      const r = await syncTeamsNow();
      const rep = r.report;
      markSynced();
      await onrefreshvault();
      await loadAll();
      onsuccess(
        rep.warnings?.length
          ? `Sinkronisasi team selesai dengan catatan: ${rep.warnings.join('; ')}`
          : !r.applied && r.changes.length
            ? 'Perubahan Anda terkirim. Ada pembaruan team yang menunggu persetujuan: pilih Sinkronkan di bilah atas.'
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
      markSynced();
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
      markSynced();
      await onrefreshvault();
      await loadAll();
      onsuccess(`Berhasil bergabung ke team "${joined.name}".`);
    } catch (e) {
      onerror(errorText(e));
    } finally {
      busy = false;
    }
  }

  async function inviteMember(e?: SubmitEvent, presetLogin?: string) {
    e?.preventDefault();
    if (!activeTeam) return;
    const login = (presetLogin ?? inviteLogin).trim();
    if (!login) return;
    busy = true;
    try {
      const res = await invoke<{ inviteCode: string; shareCreated?: boolean }>('team_invite', {
        teamId: activeTeam.id,
        memberLogin: login,
      });
      generatedInvite = { code: res.inviteCode, target: login };
      inviteLogin = '';
      dialog = 'invite';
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
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await loadTeamDetail(activeTeam.id);
      onsuccess(sentText(`Peran ${m.displayName || m.login} diperbarui ke ${role.toUpperCase()}.`, sent));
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
      markSynced();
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
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await onrefreshvault();
      await loadAll();
      onsuccess(
        sentText(
          shareToTeam
            ? 'Item dibagikan/diusulkan ke team dan disinkronkan.'
            : 'Item dikembalikan ke pribadi dan disinkronkan.',
          sent
        )
      );
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function bulkApplyScope(shareToTeam: boolean, stripSecrets = false) {
    if (!activeTeam || !selectedAssetKeys.length || busy) return;
    busy = true;
    try {
      for (const key of selectedAssetKeys) {
        const idx = key.indexOf(':');
        const kind = key.slice(0, idx) as AssetKind;
        const recordId = key.slice(idx + 1);
        await invoke('team_set_record_scope', {
          kind,
          recordId,
          teamId: shareToTeam && canManage ? activeTeam.id : null,
          proposedTeamId: shareToTeam && !canManage ? activeTeam.id : null,
          stripSecrets: canManage && stripSecrets && (kind === 'host' || kind === 'database'),
        });
      }
      const n = selectedAssetKeys.length;
      selectedAssetKeys = [];
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await onrefreshvault();
      await loadAll();
      onsuccess(sentText(shareToTeam ? `${n} aset diperbarui ke Team.` : `${n} aset dikembalikan ke pribadi.`, sent));
    } catch (e) {
      markTeamDirty(); // sebagian mungkin sudah telanjur diubah
      onerror(errorText(e));
    } finally {
      busy = false;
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
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await onrefreshvault();
      await loadAll();
      onsuccess(
        sentText(
          canManage
            ? `${count} aset ditambahkan ke team "${activeTeam.name}" dan disinkronkan.`
            : `${count} aset diusulkan ke team "${activeTeam.name}" dan disinkronkan.`,
          sent
        )
      );
    } catch (e) {
      markTeamDirty(); // sebagian mungkin sudah telanjur diubah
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

  function toggleAssetRow(key: string) {
    selectedAssetKeys = selectedAssetKeys.includes(key)
      ? selectedAssetKeys.filter(k => k !== key)
      : [...selectedAssetKeys, key];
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
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await onrefreshvault();
      await loadTeamDetail(activeTeam.id);
      onsuccess(
        sentText(
          decision === 'integrated'
            ? 'Usulan diintegrasikan ke aset team.'
            : 'Usulan ditandai tetap milik anggota.',
          sent
        )
      );
    } catch (e) {
      onerror(errorText(e));
    }
  }

  async function integrateAllPendingProposals() {
    if (!activeTeam || !pendingProposalsList.length || busy) return;
    const withSecrets = pendingProposalsList.filter(p => p.hasSecrets).length;
    if (
      !(await confirm(
        `Integrasikan ${pendingProposalsList.length} usulan ke Team?`,
        withSecrets
          ? `${withSecrets} usulan berisi kredensial/rahasia yang akan dibagikan ke seluruh anggota team.`
          : 'Seluruh usulan baru akan digabungkan ke aset team.'
      ))
    )
      return;
    busy = true;
    try {
      for (const p of pendingProposalsList) {
        await invoke('team_decide_proposal', {
          teamId: activeTeam.id,
          memberLogin: p.memberLogin,
          kind: p.kind,
          recordId: p.recordId,
          decision: 'integrated',
          stripSecrets: false,
        });
      }
      const sent = await sendTeamChanges(activeTeam.id);
      if (sent) markSynced();
      await onrefreshvault();
      await loadTeamDetail(activeTeam.id);
      onsuccess(sentText(`${pendingProposalsList.length} usulan diintegrasikan dan disinkronkan.`, sent));
    } catch (e) {
      markTeamDirty(); // sebagian mungkin sudah telanjur diubah
      onerror(errorText(e));
    } finally {
      busy = false;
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
        const teamId = activeTeam.id;
        // Pembaruan Admin yang belum diterapkan akan hilang bersama folder team: ambil dulu
        if ($teamSync.pending.some(c => c.teamId === teamId)) {
          const failure = teamFailure(await syncTeamsNow(true, [teamId]), teams, [teamId]);
          if (failure) throw new Error(failure);
        }
        await invoke('team_dissolve', { teamId, deleteAssets: false });
        forgetTeam(teamId);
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
        const teamId = activeTeam.id;
        await invoke('team_leave', { teamId });
        forgetTeam(teamId);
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
      Berbagi Host SSH, Database, SSH Key, Snippet, dan Port Forward dengan tanda tangan Ed25519 + enkripsi X25519/XChaCha20-Poly1305.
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
      Terhubung sebagai <strong>{cloudLogin}</strong> ({cloudServer}). Buat team baru sebagai Ketua atau masukkan kode undangan dari Ketua.
    </p>
    <div class="row-actions">
      <button class="button secondary" onclick={() => (dialog = 'join')}>Masukkan Kode Undangan</button>
      <button class="button primary" onclick={() => (dialog = 'create')}>
        <Plus size={16} /> Buat Team Pertama
      </button>
    </div>
  </div>
{:else}
  <div class="team-shell">
    <!-- Panel Kiri: Daftar Team (ala GoShell Windows) -->
    <aside class="panel team-list-sidebar">
      <div class="team-list-head">
        <span>Daftar Team ({teams.length})</span>
      </div>
      <div class="team-list-items">
        {#each teams as t (t.id)}
          <button
            class="team-nav-item"
            class:active={t.id === selectedTeamId}
            onclick={() => {
              selectedTeamId = t.id;
              void loadTeamDetail(t.id);
            }}
          >
            <div class="team-nav-top">
              <strong>{t.name}</strong>
              {#if t.pendingProposals > 0}
                <span class="badge danger">{t.pendingProposals}</span>
              {/if}
            </div>
            <div class="team-nav-meta">
              <span>{t.role === 'master' ? 'Ketua' : t.role === 'admin' ? 'Admin' : 'Anggota'}</span>
              <span>· {t.memberCount} org · Ep.{t.epoch ?? 1}</span>
            </div>
          </button>
        {/each}
      </div>
    </aside>

    <!-- Panel Kanan: Detail Team 5-Tab -->
    {#if activeTeam}
      <div class="team-main-area">
        <div class="panel team-summary-banner">
          <div>
            <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
              <h3 style="margin:0">{activeTeam.name}</h3>
              <span class="badge neutral">
                {activeTeam.role === 'master' ? 'Ketua' : activeTeam.role === 'admin' ? 'Admin' : 'Anggota'} · Epoch {activeTeam.epoch ?? 1}
              </span>
            </div>
            <small class="muted">
              Ketua: <strong>{activeTeam.masterDisplay || activeTeam.masterLogin}</strong> · {formatSyncLabel(lastSyncedAt)}
            </small>
          </div>
          <div class="row-actions" style="flex-wrap:wrap">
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
              <Plus size={14} /> {canManage ? 'Tambah Aset' : 'Usulkan Aset'}
            </button>
            {#if activeTeam.role === 'master'}
              <button
                class="button small secondary"
                onclick={() => {
                  inviteLogin = '';
                  generatedInvite = null;
                  dialog = 'invite';
                }}
              >
                <UserPlus size={14} /> Undang
              </button>
            {/if}
            <button class="button small secondary" disabled={busy} onclick={syncTeams}>
              <RefreshCw size={14} class={busy ? 'spin' : ''} /> Sinkronkan
            </button>
          </div>
        </div>

        <div class="page-tabs">
          <button class:active={tab === 'summary'} onclick={() => (tab = 'summary')}>
            <LayoutDashboard size={15} /> Ringkasan
          </button>
          <button class:active={tab === 'assets'} onclick={() => (tab = 'assets')}>
            <Server size={15} /> Aset <span>{teamOwnedAssets.length}</span>
          </button>
          <button class:active={tab === 'members'} onclick={() => (tab = 'members')}>
            <Users size={15} /> Anggota <span>{activeMembers.length + (activeMembers.some(m => m.role === 'master') ? 0 : 1)}</span>
          </button>
          {#if canManage}
            <button class:active={tab === 'proposals'} onclick={() => (tab = 'proposals')}>
              <Shield size={15} /> Usulan <span>{proposals.length}</span>
            </button>
          {/if}
          <button class:active={tab === 'settings'} onclick={() => (tab = 'settings')}>
            <Settings2 size={15} /> Pengaturan
          </button>
        </div>

        {#if tab === 'summary'}
          {@const waiting = $teamSync.pending.find(c => c.teamId === activeTeam.id)}
          {@const recent = $teamSync.recent?.changes.find(c => c.teamId === activeTeam.id)}
          {#if waiting || recent}
            <div class="notice" style="justify-content:space-between">
              <RefreshCw size={17} />
              <div style="flex:1">
                <strong>{waiting ? 'Pembaruan team menunggu persetujuan' : 'Pembaruan team terakhir sudah diterapkan'}</strong>
                <span>{teamSummaryText((waiting ?? recent)!)}</span>
              </div>
              <button class="button secondary small" onclick={onteamdetails}>Lihat</button>
            </div>
          {/if}
          <!-- 4 Kartu Metrik Dapat Diklik -->
          <div class="team-metric-grid">
            <button class="panel team-metric-card" onclick={() => (tab = 'members')}>
              <small>Anggota Aktif</small>
              <strong>{activeMembers.length + (activeMembers.some(m => m.role === 'master') ? 0 : 1)}</strong>
              <span>Termasuk Ketua</span>
            </button>
            <button class="panel team-metric-card" onclick={() => (tab = 'members')}>
              <small>Undangan Menunggu</small>
              <strong>{pendingInvites.length}</strong>
              <span>Belum bergabung</span>
            </button>
            <button class="panel team-metric-card" onclick={() => (tab = 'assets')}>
              <small>Aset Team</small>
              <strong>{teamOwnedAssets.length}</strong>
              <span>Host, DB, Key, Snippet, Forward</span>
            </button>
            <button class="panel team-metric-card" onclick={() => (canManage ? (tab = 'proposals') : (tab = 'assets'))}>
              <small>Usulan Baru</small>
              <strong>{pendingProposalsList.length}</strong>
              <span>{canManage ? 'Menunggu review' : 'Usulan anggota'}</span>
            </button>
          </div>

          <div class="team-summary-cols">
            <!-- Perlu Tindakan -->
            <section class="panel" style="padding:14px">
              <h4 style="margin:0 0 10px 0">Perlu Tindakan</h4>
              {#if !pendingProposalsList.length && !pendingInvites.length && !assetsWithSecretsCount}
                <div class="compact-empty" style="padding:18px 0">
                  <Check size={20} />
                  <p style="margin:6px 0 0">Semua beres — tidak ada tindakan tertunda.</p>
                </div>
              {:else}
                <div class="team-action-list">
                  {#if canManage && pendingProposalsList.length > 0}
                    <button class="team-action-row" onclick={() => (tab = 'proposals')}>
                      <ShieldAlert size={15} />
                      <span><strong>{pendingProposalsList.length} usulan aset</strong> dari anggota menunggu keputusan</span>
                    </button>
                  {/if}
                  {#if pendingInvites.length > 0}
                    <button class="team-action-row" onclick={() => (tab = 'members')}>
                      <UserPlus size={15} />
                      <span><strong>{pendingInvites.length} undangan</strong> belum diaktifkan anggota</span>
                    </button>
                  {/if}
                  {#if assetsWithSecretsCount > 0}
                    <button
                      class="team-action-row"
                      onclick={() => {
                        assetScope = 'secrets';
                        tab = 'assets';
                      }}
                    >
                      <KeyRound size={15} />
                      <span><strong>{assetsWithSecretsCount} aset</strong> membagikan kredensial/rahasia ke team</span>
                    </button>
                  {/if}
                </div>
              {/if}
            </section>

            <!-- Isi Team Per Jenis -->
            <section class="panel" style="padding:14px">
              <h4 style="margin:0 0 10px 0">Rincian Aset di "{activeTeam.name}"</h4>
              <div class="team-breakdown-list">
                {#each [
                  { k: 'host' as AssetKind, label: 'Host SSH' },
                  { k: 'database' as AssetKind, label: 'Koneksi Database' },
                  { k: 'sshkey' as AssetKind, label: 'SSH Key' },
                  { k: 'snippet' as AssetKind, label: 'Snippet' },
                  { k: 'portforward' as AssetKind, label: 'Port Forward' },
                ] as row}
                  <button
                    class="team-breakdown-row"
                    onclick={() => {
                      assetKind = row.k;
                      assetScope = 'team';
                      tab = 'assets';
                    }}
                  >
                    <span>{row.label}</span>
                    <strong>{teamOwnedAssets.filter(a => a.kind === row.k).length}</strong>
                  </button>
                {/each}
              </div>
            </section>
          </div>
        {:else if tab === 'assets'}
          <div class="host-tools" style="margin-bottom:10px;flex-wrap:wrap">
            <div class="search-field" style="flex:1;min-width:190px">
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
              <button class:active={assetScope === 'secrets'} onclick={() => (assetScope = 'secrets')}>Dengan Rahasia</button>
            </div>
          </div>

          {#if selectedAssetKeys.length > 0 && canManage}
            <div class="panel" style="padding:8px 12px;margin-bottom:10px;display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap">
              <span><strong>{selectedAssetKeys.length} aset dipilih</strong></span>
              <div class="row-actions">
                <button class="button small primary" disabled={busy} onclick={() => void bulkApplyScope(true, false)}>
                  Bagikan ke Team
                </button>
                <button class="button small secondary" disabled={busy} onclick={() => void bulkApplyScope(true, true)}>
                  Tanpa Rahasia
                </button>
                <button class="button small secondary" disabled={busy} onclick={() => void bulkApplyScope(false)}>
                  Kembalikan Pribadi
                </button>
                <button class="button small secondary" onclick={() => (selectedAssetKeys = [])}>Batal</button>
              </div>
            </div>
          {/if}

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
                    {#if canManage}<th style="width:32px"></th>{/if}
                    <th>Jenis</th>
                    <th>Nama Item</th>
                    <th>Status Kepemilikan</th>
                    <th>Aksi Team</th>
                  </tr>
                </thead>
                <tbody>
                  {#each visibleAssets as item (item.key)}
                    <tr>
                      {#if canManage}
                        <td>
                          <input
                            type="checkbox"
                            checked={selectedAssetKeys.includes(item.key)}
                            onchange={() => toggleAssetRow(item.key)}
                          />
                        </td>
                      {/if}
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
          <div class="host-tools" style="margin-bottom:10px">
            <div class="search-field" style="flex:1">
              <Search size={15} />
              <input bind:value={memberSearch} placeholder="Cari nama, email, atau username Nextcloud…" />
              {#if memberSearch}
                <button class="icon-button" aria-label="Hapus pencarian" onclick={() => (memberSearch = '')}><X size={13} /></button>
              {/if}
            </div>
          </div>

          <div class="panel table-panel" style="margin-bottom:12px">
            <table>
              <thead>
                <tr>
                  <th>Anggota Aktif</th>
                  <th>Peran</th>
                  <th>Status</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {#if !activeMembers.some(m => m.role === 'master' || m.login.toLowerCase() === activeTeam.masterLogin.toLowerCase())}
                  <tr>
                    <td>
                      <div style="display:flex;align-items:center;gap:10px">
                        <span class="profile-avatar">{(activeTeam.masterDisplay || activeTeam.masterLogin || 'K')[0].toUpperCase()}</span>
                        <div>
                          <strong>{activeTeam.masterDisplay || activeTeam.masterLogin}</strong>
                          <div><code>{activeTeam.masterLogin}</code></div>
                        </div>
                      </div>
                    </td>
                    <td><span class="badge neutral">Ketua</span></td>
                    <td><span class="badge success">Aktif</span></td>
                    <td></td>
                  </tr>
                {/if}
                {#each activeMembers as m (m.login)}
                  <tr>
                    <td>
                      <div style="display:flex;align-items:center;gap:10px">
                        <span class="profile-avatar">{(m.displayName || m.email || m.login || 'A')[0].toUpperCase()}</span>
                        <div>
                          <strong>{m.displayName || m.email || m.login}</strong>
                          {#if m.email && m.displayName !== m.email}
                            <small class="muted"> · {m.email}</small>
                          {/if}
                          <div><code>{m.login}</code></div>
                        </div>
                      </div>
                    </td>
                    <td>
                      <span class="badge neutral">
                        {m.role === 'master' ? 'Ketua' : m.role === 'admin' ? 'Admin' : 'Anggota'}
                      </span>
                    </td>
                    <td>
                      <span class="badge" class:success={m.status === 'active'}>
                        {m.status === 'active' ? 'Aktif' : 'Dikeluarkan'}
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
              </tbody>
            </table>
          </div>

          {#if pendingInvites.length > 0}
            <div class="panel table-panel">
              <div class="section-heading">
                <h3><UserPlus size={15} /> Undangan Menunggu ({pendingInvites.length})</h3>
              </div>
              <table>
                <tbody>
                  {#each pendingInvites as inv (inv.login)}
                    <tr>
                      <td>
                        <strong>{inv.displayName || inv.login}</strong>
                        <div><code>{inv.login}</code></div>
                      </td>
                      <td><span class="badge neutral">Menunggu Gabung</span></td>
                      <td>
                        <div class="row-actions">
                          {#if activeTeam.role === 'master'}
                            <button
                              class="button small secondary"
                              disabled={busy}
                              onclick={() => void inviteMember(undefined, inv.login)}
                            >
                              <KeyRound size={13} /> Kode Baru
                            </button>
                          {/if}
                          {#if canManage}
                            <button
                              class="icon-button danger-text"
                              aria-label="Batalkan undangan"
                              onclick={() => removeMember(inv)}
                            >
                              <Trash2 size={14} />
                            </button>
                          {/if}
                        </div>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        {:else if tab === 'proposals'}
          <div class="host-tools" style="margin-bottom:10px;justify-content:space-between;flex-wrap:wrap">
            <select bind:value={proposalMemberFilter} aria-label="Filter pengusul" style="width:auto">
              <option value="all">Semua Pengusul ({proposals.length})</option>
              {#each proposalMembers as login}
                <option value={login}>{login}</option>
              {/each}
            </select>
            {#if pendingProposalsList.length > 0}
              <button class="button small primary" disabled={busy} onclick={() => void integrateAllPendingProposals()}>
                <Check size={14} /> Integrasikan Semua ({pendingProposalsList.length})
              </button>
            {/if}
          </div>
          <div class="panel table-panel">
            {#if !filteredProposals.length}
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
                  {#each filteredProposals as p (`${p.memberLogin}:${p.recordId}`)}
                    <tr>
                      <td><strong>{p.memberDisplay || p.memberLogin}</strong></td>
                      <td><span class="badge neutral">{p.kind.toUpperCase()}</span></td>
                      <td>
                        <strong>{p.label}</strong>
                        {#if p.hasSecrets}<span class="badge danger" style="margin-left:6px">Berisi Rahasia</span>{/if}
                        <div><small class="muted">{p.summary}</small></div>
                      </td>
                      <td><span class="badge neutral">{p.decision}</span></td>
                      <td>
                        <div class="row-actions">
                          <button
                            class="button small primary"
                            onclick={() => decideProposal(p, 'integrated', false)}
                          >
                            Integrasikan
                          </button>
                          {#if p.kind === 'host' || p.kind === 'database'}
                            <button
                              class="button small secondary"
                              onclick={() => decideProposal(p, 'integrated', true)}
                            >
                              Tanpa Rahasia
                            </button>
                          {/if}
                          <button
                            class="button small secondary"
                            onclick={() => decideProposal(p, 'keepmember', false)}
                          >
                            Milik Anggota
                          </button>
                        </div>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          </div>
        {:else if tab === 'settings'}
          <div class="panel" style="padding:16px;display:flex;flex-direction:column;gap:14px">
            <TeamSyncSetting />
            <div>
              <h3 style="margin:0 0 6px 0">Informasi & Enkripsi Team</h3>
              <p class="muted" style="margin:0;font-size:12.5px">
                ID Team: <code>{activeTeam.id}</code> · Server Nextcloud: <code>{activeTeam.server}</code> · Versi Kunci Enkripsi: <strong>Epoch {activeTeam.epoch ?? 1}</strong>
              </p>
            </div>
            <div class="notice">
              <Shield size={17} />
              <div>
                <strong>Keamanan End-to-End</strong>
                <span>
                  Data dienkripsi dengan XChaCha20-Poly1305 & ditandatangani Ed25519. Host milik Team otomatis menonaktifkan Agent Forwarding dan X11 Forwarding, dan <code>known_hosts</code> tetap diverifikasi di tiap perangkat.
                </span>
              </div>
            </div>
            <div class="panel" style="padding:14px;border-color:var(--red-line);background:var(--red-faint);display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
              <div>
                <strong style="color:var(--red);display:flex;align-items:center;gap:6px">
                  <AlertTriangle size={15} /> Zona Berbahaya
                </strong>
                <p class="muted" style="margin:4px 0 0;font-size:12px">
                  {activeTeam.role === 'master'
                    ? 'Membubarkan team akan mencabut akses di Nextcloud dan mengembalikan aset lokal Anda menjadi pribadi.'
                    : 'Keluar dari team akan menghapus seluruh aset team dari perangkat ini.'}
                </p>
              </div>
              <button class="button destructive small" disabled={busy} onclick={leaveOrDissolve}>
                <LogOut size={14} /> {activeTeam.role === 'master' ? 'Bubarkan Team' : 'Keluar Team'}
              </button>
            </div>
          </div>
        {/if}
      </div>
    {/if}
  </div>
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
    subtitle="Masukkan kode undangan terenkripsi yang diberikan oleh Ketua Team."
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
      <form onsubmit={e => void inviteMember(e)}>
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
  .team-shell {
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    gap: 14px;
    align-items: start;
  }
  @media (max-width: 900px) {
    .team-shell {
      grid-template-columns: 1fr;
    }
  }
  .team-list-sidebar {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .team-list-head {
    font-size: 11px;
    font-weight: 600;
    color: var(--muted);
    padding: 2px 6px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .team-list-items {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .team-nav-item {
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-align: left;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--text);
    cursor: pointer;
  }
  .team-nav-item:hover {
    background: var(--hover);
  }
  .team-nav-item.active {
    background: var(--accent-faint);
    border-color: var(--accent-line);
  }
  .team-nav-top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 6px;
  }
  .team-nav-meta {
    font-size: 11px;
    color: var(--muted);
    display: flex;
    gap: 4px;
  }
  .team-main-area {
    min-width: 0;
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
  .team-metric-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 10px;
    margin-bottom: 12px;
  }
  .team-metric-card {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px;
    text-align: left;
    cursor: pointer;
    color: var(--text);
  }
  .team-metric-card:hover {
    border-color: var(--accent-line);
  }
  .team-metric-card small {
    font-size: 11px;
    color: var(--muted);
  }
  .team-metric-card strong {
    font-size: 24px;
    line-height: 1.1;
  }
  .team-metric-card span {
    font-size: 11px;
    color: var(--text-secondary);
  }
  .team-summary-cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 12px;
  }
  .team-action-list,
  .team-breakdown-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .team-action-row,
  .team-breakdown-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg);
    color: var(--text);
    cursor: pointer;
    text-align: left;
    font-size: 12px;
  }
  .team-breakdown-row {
    justify-content: space-between;
  }
  .team-action-row:hover,
  .team-breakdown-row:hover {
    border-color: var(--accent-line);
  }
  .team-picker-list {
    max-height: 290px;
    overflow-y: auto;
    border: 1px solid var(--border);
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
    background: var(--hover);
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
</style>
