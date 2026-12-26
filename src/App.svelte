<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke, isTauri } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { isMac, mod, shortcut, modLabel } from './lib/platform';
  import {
    Plug,
    Cloud,
    Video,
    Camera,
    ChevronDown,
    Radio,
    Activity,
    ArrowDownToLine,
    ArrowRight,
    ArrowUpRight,
    BookOpen,
    Bot,
    Check,
    ChevronRight,
    Clock3,
    Code2,
    Copy,
    Database,
    FileCode2,
    Fingerprint,
    FolderOpen,
    Globe,
    Grid2X2,
    HardDrive,
    HelpCircle,
    KeyRound,
    LoaderCircle,
    LockKeyhole,
    Monitor,
    Moon,
    PanelLeftClose,
    PanelsTopLeft,
    Pencil,
    Plus,
    RefreshCw,
    Search,
    Server,
    Settings2,
    ShieldCheck,
    ShieldAlert,
    SlidersHorizontal,
    SquareTerminal,
    Sun,
    Terminal,
    Square,
    Trash2,
    Undo2,
    Upload,
    Users,
    X,
  } from '@lucide/svelte';
  import UpdaterPanel from './components/UpdaterPanel.svelte';
  import UpdateNotifier from './components/UpdateNotifier.svelte';
  import ConnectionsPage from './components/ConnectionsPage.svelte';
  import type { Profile } from './components/ConnectionsPage.svelte';
  import X11Settings from './components/X11Settings.svelte';
  import AuthChallenge from './components/AuthChallenge.svelte';
  import HelloControl from './components/HelloControl.svelte';
  import HostEditor from './components/HostEditor.svelte';
  import RecordingsPage from './components/RecordingsPage.svelte';
  import ScreenshotsPage from './components/ScreenshotsPage.svelte';
  import { findScreen, localIso, localStamp, rectOf, setShotHiding, settle, type ShotSource } from './lib/shots';
  import PasswordField from './components/PasswordField.svelte';
  import StrengthMeter from './components/StrengthMeter.svelte';
  import ServerInfoPanel from './components/ServerInfoPanel.svelte';
  import HostsPage from './components/HostsPage.svelte';
  import TeamPage from './components/TeamPage.svelte';
  import TeamSyncBar from './components/TeamSyncBar.svelte';
  import TeamSyncDetails from './components/TeamSyncDetails.svelte';
  import TeamSyncSetting from './components/TeamSyncSetting.svelte';
  import {
    hasPendingUpdate,
    markTeamDirty,
    pendingTeams,
    resetTeamSync,
    setTeamRunner,
    syncTeamsManual,
    syncTeamsNow,
    teamApplyPending,
    teamSeen,
    teamSync,
    teamSyncWanted,
  } from './lib/teamSync';
  import { notice as teamNotice, teamFailure, type TeamSyncResult } from './lib/teamSyncPlan';
  import CliDictionary from './components/CliDictionary.svelte';
  import ApiClientPage from './components/ApiClientPage.svelte';
  import HelpModal from './components/HelpModal.svelte';
  import TerminalSidePanel from './components/TerminalSidePanel.svelte';
  import type { SidePanelTab } from './components/TerminalSidePanel.svelte';
  import {
    extractSnippetParams,
    getSnippetHostScope,
    renderSnippetCommand,
    setSnippetHostScope,
  } from './lib/snippets';
  import type { SnippetParam } from './lib/snippets';
  import Modal from './components/Modal.svelte';
  import TerminalPane from './components/TerminalPane.svelte';
  import SftpPage from './components/SftpPage.svelte';
  import DatabasePage from './components/DatabaseWorkspace.svelte';
  import ForwardingPage from './components/ForwardingPage.svelte';
  import AccountPage from './components/AccountPage.svelte';
  import AgentPage from './components/AgentPage.svelte';
  import AgentApproval from './components/AgentApproval.svelte';
  import { agentColor } from './lib/agent';
  import type { AgentOpenTab, AgentView, ApprovalRequest } from './lib/agent';
  import logo from './assets/logo.png';
  import { defaultPreferences, errorText } from './lib/types';
  import { drafts } from './lib/drafts';
  import { mergeEdit } from './lib/mergeEdit';
  import type {
    ApiError,
    AppStatus,
    AuditReport,
    Challenge,
    HighlightMode,
    Host,
    HostDraft,
    Key,
    KnownHost,
    Page,
    Preferences,
    Snippet,
    Tab,
    TerminalThemeId,
  } from './lib/types';
  /** Nama OS di label antarmuka (Linux atau macOS). */
  const osName = isMac ? 'macOS' : 'Linux';

  let status = $state<AppStatus>({
    version: '0.9.0',
    vaultExists: false,
    unlocked: false,
    dataDir: '',
    platform: '',
  });
  let loading = $state(true);
  let native = $state(false);
  let unlocked = $state(false);
  let password = $state('');
  let repeated = $state('');
  let restoreMode = $state(false);
  let authBusy = $state(false);
  let authError = $state('');
  let hosts = $state<Host[]>([]);
  let keys = $state<Key[]>([]);
  let snippets = $state<Snippet[]>([]);
  let knownHosts = $state<KnownHost[]>([]);
  let page = $state<Page>('hosts');
  let collapsed = $state(false);
  let editingHost = $state<Host | null | undefined>(undefined);
  /** Host yang mau diedit padahal punya pembaruan team yang belum diterapkan. */
  let editAsk = $state<Host | null>(null);
  let teamDetails = $state(false);
  let connectionChoice = $state<Host | null>(null);

  function connectHost(host: Host) {
    if (tabs.some(t => t.hostId === host.id && ['connecting', 'connected'].includes(t.state)))
      connectionChoice = host;
    else openTerminal('ssh', host);
  }

  let updateVersion = $state('');
  let focusMode = $state(false);
  let helpOpen = $state(false);
  let snippetParamModal = $state<{
    command: string;
    execute: boolean;
    params: SnippetParam[];
    values: Record<string, string>;
  } | null>(null);
  let sidePanel = $state<SidePanelTab | null>(null);
  let tabHistory = $state<Record<string, string[]>>({});

  function toggleSidePanel(target: SidePanelTab) {
    if (!tabs.length) {
      if (target === 'cli') navigate('cli_dict');
      else if (target === 'snippets') navigate('snippets');
      else navigate('logs');
      return;
    }
    page = 'terminal';
    sidePanel = sidePanel === target ? null : target;
  }

  function pushTabHistory(tabId: string, cmd: string) {
    const prev = tabHistory[tabId] ?? [];
    tabHistory = {
      ...tabHistory,
      [tabId]: [cmd, ...prev.filter(x => x !== cmd)].slice(0, 100),
    };
  }

  function toggleFocus() {
    if (!tabs.length) return;
    focusMode = !focusMode;
    if (focusMode) page = 'terminal';
  }

  let tabs = $state<Tab[]>([]);
  let activeTab = $state('');
  let split = $state(false);
  let broadcastTargets = $state<string[]>([]);
  let draftBroadcast = $state<string[]>([]);
  let broadcastCmd = $state('');
  let monitorHost = $state<Host | null>(null);
  const activeBroadcast = $derived(
    broadcastTargets.filter(id => tabs.some(t => t.id === id && t.state === 'connected'))
  );
  const monitoredHost = $derived(
    hosts.find(h => h.id === tabs.find(t => t.id === activeTab && t.state === 'connected')?.hostId)
  );
  const activeConnectedTab = $derived(
    tabs.find(t => t.id === activeTab && t.state === 'connected') ?? null
  );

  function chooseBroadcast() {
    draftBroadcast = tabs.filter(t => t.state === 'connected').map(t => t.id);
    dialog = 'broadcast';
  }

  $effect(() => {
    if (broadcastTargets.length > 1 && activeBroadcast.length < 2) broadcastTargets = [];
  });

  let preferences = $state<Preferences>({ ...defaultPreferences });
  let toast = $state<{ text: string; type: 'error' | 'success' } | null>(null);
  let toastTimer: ReturnType<typeof setTimeout>;
  let dialog = $state<'key' | 'snippet' | 'password' | 'palette' | 'broadcast' | null>(null);
  let keyLabel = $state('');
  let keyPassphrase = $state('');
  let keyBusy = $state(false);
  let snippetId = $state('');
  let snippetLabel = $state('');
  let snippetCommand = $state('');
  let snippetHostId = $state('');
  let snippetBusy = $state(false);
  let oldPassword = $state('');
  let newPassword = $state('');
  let newRepeated = $state('');
  let changingPassword = $state(false);
  let keyTab = $state<'keys' | 'known'>('keys');
  let audit = $state<AuditReport | null>(null);
  let auditBusy = $state(false);
  let paletteSearch = $state('');

  type Prompt = {
    kind: 'confirm' | 'trust' | 'paste';
    title: string;
    message: string;
    detail?: string;
    challenge?: Challenge;
    danger?: boolean;
    action?: string;
    resolve: (accepted: boolean) => void;
  };
  let prompt = $state<Prompt | null>(null);
  let promptBusy = $state(false);
  const promptQueue: Prompt[] = [];

  const nav = [
    { id: 'hosts' as Page, label: 'Hosts', icon: Server, key: '1', color: '#3B82F6' },
    { id: 'keys' as Page, label: 'Keychain', icon: KeyRound, key: '2', color: '#F59E0B' },
    { id: 'forwards' as Page, label: 'Port Forwarding', icon: ArrowUpRight, key: '3', color: '#10B981' },
    { id: 'sftp' as Page, label: 'SFTP', icon: FolderOpen, key: '4', color: '#06B6D4' },
    { id: 'database' as Page, label: 'Database', icon: Database, key: '5', color: '#F97316' },
    { id: 'api_client' as Page, label: 'API Client', icon: Globe, key: '', color: '#0EA5E9' },
    { id: 'team' as Page, label: 'Team', icon: Users, key: '', color: '#6366F1' },
    { id: 'cli_dict' as Page, label: 'Kamus CLI', icon: BookOpen, key: '', color: '#22C55E' },
    { id: 'agent' as Page, label: 'Agen AI', icon: Bot, key: '', color: '#A78BFA' },
    { id: 'snippets' as Page, label: 'Snippets', icon: FileCode2, key: '6', color: '#8B5CF6' },
    { id: 'known' as Page, label: 'Known Hosts', icon: Fingerprint, key: '7', color: '#EC4899' },
    { id: 'connections' as Page, label: 'Telnet / Serial', icon: Plug, key: '0', color: '#14B8A6' },
    { id: 'logs' as Page, label: 'Logs', icon: Clock3, key: '8', color: '#64748B' },
    { id: 'audit' as Page, label: 'Audit', icon: ShieldCheck, key: '9', color: '#0EA5E9' },
  ];

  let hideAddresses = $state(false);
  let logs = $state<
    {
      id: string;
      host_label: string;
      address: string;
      started_at: number;
      ended_at: number | null;
      exit_code: number | null;
    }[]
  >([]);

  const confirmAction = (title: string, message: string) =>
    ask({ kind: 'confirm', title, message, action: 'Lanjutkan' });

  async function loadLogs() {
    try {
      logs = await invoke('logs_list');
    } catch (e) {
      notify(errorText(e));
    }
  }

  async function duplicateHost(host: Host) {
    try {
      await invoke('host_duplicate', { id: host.id });
      markTeamDirty();
      await refresh();
    } catch (e) {
      notify(errorText(e));
    }
  }

  let cloudBusy = $state(false);
  /** Penyedia yang salinannya masih memakai master password lama. Dicoba disamakan terus sampai berhasil. */
  let oldKeyClouds = $state.raw<string[]>([]);
  $effect(() => {
    if (!unlocked || !oldKeyClouds.length) return;
    const timer = setInterval(() => void syncCloud(false), 30_000);
    return () => clearInterval(timer);
  });
  let cloudMessage = $state('Cloud belum disinkronkan');
  let lastSync = $state(0);
  let accountInfo = $state<{
    displayName: string;
    email: string;
    login: string;
    nextcloudConnected: boolean;
    googleConnected: boolean;
  }>({
    displayName: '',
    email: '',
    login: '',
    nextcloudConnected: false,
    googleConnected: false,
  });

  const accountTitle = $derived(
    accountInfo.displayName || accountInfo.email || accountInfo.login || 'Akun'
  );
  const accountInitial = $derived((accountTitle.trim()[0] || 'G').toUpperCase());
  const accountSubtitle = $derived(
    accountInfo.nextcloudConnected && accountInfo.googleConnected
      ? 'GoCloud · Drive'
      : accountInfo.nextcloudConnected
        ? accountInfo.email && accountInfo.email !== accountTitle
          ? accountInfo.email
          : 'GoCloud / Nextcloud'
        : accountInfo.googleConnected
          ? 'Google Drive'
          : 'Vault · GoCloud · Drive'
  );

  async function refreshAccountInfo() {
    try {
      const st = await invoke<{
        nextcloudConnected?: boolean;
        googleConnected?: boolean;
        displayName?: string;
        email?: string;
        login?: string;
      }>('cloud_status');
      accountInfo = {
        displayName: st.displayName?.trim() || '',
        email: st.email?.trim() || '',
        login: st.login?.trim() || '',
        nextcloudConnected: !!st.nextcloudConnected,
        googleConnected: !!st.googleConnected,
      };
    } catch {
      accountInfo = {
        displayName: '',
        email: '',
        login: '',
        nextcloudConnected: false,
        googleConnected: false,
      };
    }
  }

  async function syncCloud(manual = true) {
    if (cloudBusy || !unlocked) return;
    cloudBusy = true;
    const behind = oldKeyClouds;
    try {
      const account = await invoke<{ connected: boolean; nextcloudConnected?: boolean }>('cloud_status');
      if (!account.connected) {
        cloudMessage = 'Cloud belum terhubung';
        oldKeyClouds = []; // akunnya sudah diputus: tidak ada lagi salinan yang harus disamakan
        if (manual) page = 'account';
        return;
      }
      cloudMessage = 'Menyinkronkan…';
      const cloud = await invoke<{ localChanged: boolean }>('cloud_sync');
      // Sinkron yang dimulai sebelum password diganti tidak dihitung
      if (oldKeyClouds === behind) oldKeyClouds = [];
      let teamError: unknown = null;
      if (account.nextcloudConnected) {
        // Tombol sync: team ikut dicek sekarang juga, dan bilah yang dipilih "Nanti" muncul lagi. Perubahan sendiri
        // selalu terkirim; pembaruan dari Ketua/Admin mengikuti pengaturan "Sinkron Team".
        // Berkala: menurut periodenya, bila ada perubahan sendiri, atau bila perangkat lain milik pengguna mungkin sudah
        // menerapkan pembaruan yang masih ditanyakan di sini.
        if (manual) teamError = await syncTeamsManual();
        else if (teamSyncWanted() || (cloud.localChanged && $teamSync.pending.length))
          await syncTeamsNow().catch(() => {});
      }
      if (!unlocked) return;
      await refresh();
      lastSync = Date.now();
      cloudMessage = account.nextcloudConnected ? 'Cloud & Team tersinkron' : 'Cloud tersinkron';
      if (teamError) {
        cloudMessage = 'Sinkron team perlu diperiksa';
        notify(`Cloud tersinkron, tetapi sinkron team gagal: ${errorText(teamError)}`);
      } else if (manual) notify('Sinkronisasi Cloud & Team selesai.', 'success');
    } catch (e) {
      if (unlocked) {
        cloudMessage = 'Sinkronisasi perlu diperiksa';
        if (manual) {
          notify(errorText(e));
          page = 'account';
        }
      }
    } finally {
      cloudBusy = false;
    }
  }

  // Sinkron Team: saat Mati (tanya dulu) tetap dicek tanpa mengubah data, saat vault dibuka lalu tiap 30 menit;
  // selain itu menurut periode pilihan. Lihat lib/teamSync.ts.
  setTeamRunner(
    (apply, only) => invoke<TeamSyncResult>('team_sync_run', { apply, only: only ?? null }),
    async (r, changed) => {
      if (!unlocked) return;
      if (changed) await refresh();
      if (!r) return;
      const text = teamNotice(r.report);
      const revoked = r.report.revokedTeams.length > 0;
      if (text) notify(text, revoked ? 'error' : 'success', revoked);
    }
  );

  $effect(() => {
    if (!native || !unlocked) return;
    const tick = async () => {
      if (cloudBusy || !teamSyncWanted()) return;
      try {
        // Tanpa team: kembali seketika tanpa jaringan. Tanpa akun Nextcloud: galat not_connected, diabaikan.
        await syncTeamsNow();
      } catch {
        /* jaringan / server: dicoba lagi pada detak berikutnya */
      }
    };
    const first = setTimeout(() => void tick(), 3000);
    const timer = setInterval(() => void tick(), 60000);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
    };
  });

  /** false = gagal (sudah diberitahukan). */
  /** `only` = terapkan hanya team ini; team lain tetap menunggu persetujuan. */
  async function applyTeamUpdates(only?: string[]): Promise<boolean> {
    try {
      const r = await teamApplyPending(only);
      if (r) {
        const failure = r.failedTeams.length
          ? teamFailure(r, await invoke<{ id: string; name: string }[]>('teams_list'), only)
          : null;
        if (failure) {
          notify(failure);
          return false;
        }
        if (!teamNotice(r.report)) notify('Data team diperbarui.', 'success');
      }
      teamDetails = false;
      return true;
    } catch (e) {
      notify(`Sinkron team gagal: ${errorText(e)}`);
      return false;
    }
  }

  function editHost(h: Host) {
    if (hasPendingUpdate(h.id)) editAsk = h;
    else editingHost = h;
  }

  async function answerEditAsk(syncFirst: boolean) {
    const h = editAsk;
    if (!h) return;
    // Gagal: dialog tetap terbuka, supaya data lama tidak diam-diam diedit dan menimpa pembaruan itu
    // Yang menentukan: pembaruan host ini sudah masuk atau belum (bisa saja yang gagal hanya unggahan sesudahnya)
    const ok = !syncFirst || (await applyTeamUpdates(pendingTeams(h.id)));
    if (editAsk !== h) return; // dibatalkan, atau vault dikunci selagi menunggu
    if (syncFirst && hasPendingUpdate(h.id)) {
      if (ok) notify('Pembaruan team untuk host ini belum diterapkan. Coba lagi.');
      return;
    }
    editAsk = null;
    const fresh = hosts.find(x => x.id === h.id);
    if (fresh) editingHost = fresh; // tidak ada lagi: dihapus oleh pembaruan itu
  }

  $effect(() => {
    if (!native || !unlocked || !preferences.autoSyncMinutes) return;
    const timer = setInterval(() => void syncCloud(false), preferences.autoSyncMinutes * 60000);
    return () => clearInterval(timer);
  });

  const connected = $derived(tabs.filter(t => t.state === 'connected').length);
  const visibleTabs = $derived(
    split
      ? tabs
          .slice(
            Math.max(0, tabs.findIndex(t => t.id === activeTab) - 3),
            Math.max(0, tabs.findIndex(t => t.id === activeTab) - 3) + 4
          )
          .map(t => t.id)
      : [activeTab]
  );
  const paletteHosts = $derived(
    hosts
      .filter(h => `${h.label} ${h.hostname} ${h.group}`.toLowerCase().includes(paletteSearch.toLowerCase()))
      .slice(0, 8)
  );

  /** Pemberitahuan penting yang sedang tampil: pesan berikutnya ditambahkan di belakangnya, tidak menimpanya. */
  let kept = '';

  function notify(text: string, type: 'error' | 'success' = 'error', keep = false) {
    if (kept && toast) {
      text = `${kept} ${text}`;
      type = 'error';
    }
    kept = keep ? text : toast ? kept : '';
    toast = { text, type };
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toast = null;
      kept = '';
    }, 6500);
  }

  function ask(options: Omit<Prompt, 'resolve'>): Promise<boolean> {
    return new Promise(resolve => {
      promptQueue.push({ ...options, resolve });
      if (!prompt) prompt = promptQueue.shift() ?? null;
    });
  }

  async function finishPrompt(accepted: boolean) {
    if (!prompt || promptBusy) return;
    const current = prompt;
    promptBusy = true;
    try {
      if (accepted && current.kind === 'trust') await invoke('trust_host', { token: current.challenge!.token });
      current.resolve(accepted);
    } catch (e) {
      notify(errorText(e));
      current.resolve(false);
    } finally {
      prompt = promptQueue.shift() ?? null;
      promptBusy = false;
    }
  }

  const requestTrust = (error: ApiError) =>
    error.challenge
      ? ask({
          kind: 'trust',
          title: 'Verifikasi identitas server',
          message: 'Cocokkan fingerprint melalui jalur tepercaya sebelum menerima koneksi pertama.',
          challenge: error.challenge,
          action: 'Percayai dan hubungkan',
        })
      : Promise.resolve(false);

  const confirmPaste = (text: string) =>
    ask({
      kind: 'paste',
      title: 'Tempel ke terminal?',
      message: 'Teks berisi beberapa baris atau karakter kontrol. Baris baru dapat langsung menjalankan perintah.',
      detail: text.slice(0, 12000),
      action: 'Tempel ke terminal',
    });

  async function refresh() {
    [hosts, keys, snippets, knownHosts] = await Promise.all([
      invoke<Host[]>('hosts_list'),
      invoke<Key[]>('keys_list'),
      invoke<Snippet[]>('snippets_list'),
      invoke<KnownHost[]>('known_hosts_list'),
    ]);
    void refreshAccountInfo();
  }

  /** Buka lagi editor yang terpotong saat vault dikunci. */
  function resumeDrafts() {
    if (drafts.host) {
      const id = drafts.host.base?.id;
      const h = id ? hosts.find(x => x.id === id) : null;
      if (h === undefined) drafts.host = null; // sudah dihapus dari perangkat lain
      else editingHost = h;
    }
    const s = drafts.snippet;
    if (s) {
      drafts.snippet = null;
      snippetId = s.id;
      snippetLabel = s.label;
      snippetCommand = s.command;
      snippetHostId = s.hostId;
      snippetOriginal = s.original;
      page = 'snippets';
      dialog = 'snippet';
    } else if (drafts.database) page = 'database';
    else if (drafts.sftp.length) page = 'sftp';
    else if (drafts.forward) page = 'forwards';
  }

  async function afterHello() {
    await refresh();
    status = await invoke('app_status');
    unlocked = true;
    page = 'hosts';
    authError = '';
    resumeDrafts();
  }

  async function authenticate(e: SubmitEvent) {
    e.preventDefault();
    authError = '';
    if (!native) return;
    if (!status.vaultExists && !restoreMode && password !== repeated) {
      authError = 'Konfirmasi password belum sama.';
      return;
    }
    authBusy = true;
    try {
      if (restoreMode) {
        const imported = await invoke<boolean>('vault_import', { password });
        if (!imported) return;
      }
      await invoke('vault_open', { password, create: !status.vaultExists && !restoreMode });
      await refresh();
      status = await invoke('app_status');
      unlocked = true;
      page = 'hosts';
      resumeDrafts();
    } catch (e) {
      authError = errorText(e);
      try {
        status = await invoke('app_status');
      } catch {}
    } finally {
      password = '';
      repeated = '';
      authBusy = false;
    }
  }

  async function lock() {
    try {
      await invoke('vault_lock');
      if (dialog === 'snippet' && snippetCommand.trim())
        drafts.snippet = { id: snippetId, label: snippetLabel, command: snippetCommand, hostId: snippetHostId, original: snippetOriginal };
      tabs = [];
      agentViews = [];
      approvals = [];
      activeTab = '';
      focusMode = false;
      sidePanel = null;
      tabHistory = {};
      broadcastTargets = [];
      monitorHost = null;
      cloudMessage = 'Cloud belum disinkronkan';
      lastSync = 0;
      hosts = [];
      keys = [];
      snippets = [];
      knownHosts = [];
      audit = null;
      connectionChoice = null;
      unlocked = false;
      status.unlocked = false;
      status.vaultExists = true;
      page = 'hosts';
      dialog = null;
      editingHost = undefined;
      editAsk = null;
      teamDetails = false;
      resetTeamSync();
      prompt?.resolve(false);
      prompt = null;
      for (const queued of promptQueue.splice(0)) queued.resolve(false);
      oldPassword = '';
      newPassword = '';
      newRepeated = '';
      keyPassphrase = '';
      snippetCommand = '';
    } catch (e) {
      notify(errorText(e));
    }
  }

  function navigate(next: Page) {
    if (next !== 'terminal') broadcastTargets = [];
    page = next;
    if (next === 'audit') void loadAudit();
    if (next === 'agent') void refreshAgents();
    if (next === 'known') keyTab = 'known';
    if (next === 'keys') keyTab = 'keys';
    if (next === 'logs') void loadLogs();
    if (next === 'team') teamSeen();
  }

  function shellLabel(kind: Tab['kind']): string {
    const labels: Record<Tab['kind'], string> = {
      default: 'Shell Sistem',
      bash: 'Bash',
      zsh: 'Zsh',
      sh: 'POSIX sh',
      ssh: 'SSH',
      telnet: 'Telnet',
      serial: 'Serial',
      powershell: 'Bash',
      cmd: 'Bash',
      wsl: 'Bash',
    };
    return labels[kind] || kind;
  }

  function openTerminal(kind: Tab['kind'], host?: Host) {
    if (tabs.length >= 24) {
      notify('Batas 24 tab tercapai. Tutup salah satu tab terlebih dahulu.');
      return;
    }
    const tab: Tab = {
      id: crypto.randomUUID(),
      title: host?.label || host?.hostname || shellLabel(kind),
      kind,
      hostId: host?.id,
      terminalTheme: host?.terminalTheme,
      state: 'connecting',
      color: host?.color || '#79a9ff',
    };
    tabs = [...tabs, tab];
    activeTab = tab.id;
    page = 'terminal';
    dialog = null;
  }

  function openAdditional(p: Profile) {
    if (tabs.length >= 24) {
      notify('Batas 24 tab tercapai.');
      return;
    }
    const t: Tab = {
      id: crypto.randomUUID(),
      title: p.label,
      kind: p.kind,
      state: 'connecting',
      color: '#14B8A6',
      options: {
        address: p.address,
        port: p.port,
        echo: p.echo,
        serial: p.serial,
        acknowledgeInsecure: p.kind === 'telnet',
      },
    };
    tabs = [...tabs, t];
    activeTab = t.id;
    page = 'terminal';
  }

  function closeTab(id: string) {
    const index = tabs.findIndex(t => t.id === id);
    tabs = tabs.filter(t => t.id !== id);
    if (tabHistory[id]) {
      const next = { ...tabHistory };
      delete next[id];
      tabHistory = next;
    }
    if (activeTab === id) activeTab = tabs[Math.max(0, index - 1)]?.id ?? '';
    if (tabs.length < 2) split = false;
  }

  // ---------------------------------------------------------------- AGEN-AI
  let agentViews = $state<AgentView[]>([]);
  let approvals = $state<ApprovalRequest[]>([]);
  const approval = $derived(approvals[0] ?? null);
  /** Status hub per ID sesi tab server (diambil alih / perintah berjalan). */
  const agentTabState = $derived(
    new Map(agentViews.flatMap(a => a.tabs.map(t => [t.sessionId, { ...t, agent: a.agent, label: a.label }] as const)))
  );
  const agentTabs = $derived(new Set(agentViews.map(a => a.agentTab).filter(Boolean)));

  async function refreshAgents() {
    if (!native || !unlocked) return;
    try {
      agentViews = await invoke<AgentView[]>('agent_status');
    } catch {
      agentViews = [];
    }
  }

  // ---------------------------------------------------------------- skrinsut (docs/RENCANA-SKRINSUT.md, branch windows)
  let shotBusy = $state(false);
  let shotMenu = $state(false);
  let shotsKey = $state(0);
  let shotsReportMode = $state(false);

  $effect(() => {
    if (!shotMenu) return;
    const close = (e: PointerEvent) => {
      if (!(e.target as HTMLElement | null)?.closest('.shot-button')) shotMenu = false;
    };
    window.addEventListener('pointerdown', close, true);
    return () => window.removeEventListener('pointerdown', close, true);
  });

  function openShots(report: boolean) {
    shotMenu = false;
    shotsReportMode = report;
    shotsKey++;
    navigate('screenshots');
  }

  /** Nama menu untuk metadata skrinsut. */
  function menuLabel(): string {
    if (page === 'terminal') return 'Terminal';
    if (page === 'recordings') return 'Rekaman';
    if (page === 'screenshots') return 'Skrinsut';
    if (page === 'account') return 'Akun';
    return nav.find(n => n.id === page)?.label ?? 'GoShell';
  }

  /** Data potret untuk tab terminal `tabId` (gambar pane + teks yang terlihat). */
  function terminalCapture(tabId: string) {
    const tab = tabs.find(t => t.id === tabId);
    const screen = findScreen(tabId);
    const el = screen?.element();
    if (!tab || !screen || !el || el.classList.contains('hidden')) return null;
    return {
      rect: rectOf(el),
      text: screen.visibleText(),
      server: tab.hostId ? tab.title : null,
      tab: tab.title,
    };
  }

  async function takeShot(source: ShotSource, tabId?: string, copy = false) {
    if (shotBusy || !unlocked) return;
    shotMenu = false;
    shotBusy = true;
    // Toast lama tidak ikut terpotret; password yang sedang ditampilkan disembunyikan lagi
    toast = null;
    setShotHiding(true);
    try {
      const now = new Date();
      let req: Record<string, unknown> = { source, menu: menuLabel(), time: localIso(now), stamp: localStamp(now) };
      if (source === 'terminal') {
        const id = tabId ?? activeTab;
        if (page !== 'terminal') page = 'terminal';
        await settle();
        const t = id ? terminalCapture(id) : null;
        if (!t) {
          notify('Tidak ada terminal aktif untuk dipotret.');
          return;
        }
        req = { ...req, menu: 'Terminal', ...t };
      } else if (source === 'tampilan') {
        await settle();
        const el = document.querySelector('.workspace-content');
        req = {
          ...req,
          rect: el ? rectOf(el) : null,
          server: page === 'terminal' && activeConnectedTab?.hostId ? activeConnectedTab.title : null,
        };
      } else {
        await settle();
        req = { ...req, rect: null };
      }
      const r = await invoke<{ id: string; copied: boolean }>('shot_capture', { req });
      if (copy && !r.copied) await invoke('shot_copy', { id: r.id });
      notify(`Skrinsut ${r.id} tersimpan${copy || r.copied ? ' dan disalin' : ''} · Logs → Skrinsut`, 'success');
    } catch (e) {
      notify(errorText(e));
    } finally {
      setShotHiding(false);
      shotBusy = false;
    }
  }

  /** Agen meminta potret tab servernya (`skrinsut_terminal`): tampilkan tab, kirim area + teks layar. */
  async function agentShotRequest(req: { requestId: string; sessionId: string }) {
    const reply = (r: Record<string, unknown> | null, error?: string) =>
      invoke('shot_agent_reply', { requestId: req.requestId, req: r, error: error ?? null }).catch(() => {});
    const tab = tabs.find(t => t.id === req.sessionId || t.sessionId === req.sessionId) ?? null;
    const screen = findScreen(req.sessionId);
    const tabId = tab?.id ?? screen?.tabId;
    if (!tabId) return reply(null, 'Tab tidak ditemukan di jendela GoShell.');
    if (document.querySelector('dialog[open]')) return reply(null, 'Ada dialog terbuka di GoShell — coba lagi setelah pengguna menutupnya.');
    activeTab = tabId;
    page = 'terminal';
    await settle();
    const t = terminalCapture(tabId);
    if (!t) return reply(null, 'Tab belum siap ditampilkan.');
    const now = new Date();
    await reply({ source: 'terminal', menu: 'Terminal', time: localIso(now), stamp: localStamp(now), ...t });
  }

  function openAgent(agent: string, label: string) {
    if (tabs.length >= 24) {
      notify('Batas 24 tab tercapai. Tutup salah satu tab terlebih dahulu.');
      return;
    }
    const id = crypto.randomUUID();
    tabs = [...tabs, { id, sessionId: id, title: label, kind: `agent:${agent}`, state: 'connecting', color: agentColor(agent) }];
    activeTab = id;
    page = 'terminal';
  }

  /** Agen meminta tab server baru: buka di sebelah kiri tab agen dan tampilkan berdampingan (split). */
  function agentOpenTab(req: AgentOpenTab) {
    const host = hosts.find(h => h.id === req.hostId);
    if (!host || tabs.some(t => t.id === req.sessionId)) return;
    if (tabs.length >= 24) {
      notify('Agen AI tidak bisa membuka tab baru: batas 24 tab tercapai.');
      return;
    }
    const tab: Tab = {
      id: req.sessionId,
      sessionId: req.sessionId,
      title: host.label || host.hostname,
      kind: 'ssh',
      hostId: host.id,
      terminalTheme: host.terminalTheme,
      state: 'connecting',
      color: host.color || '#79a9ff',
    };
    const at = req.beside ? tabs.findIndex(t => t.id === req.beside) : -1;
    tabs = at >= 0 ? [...tabs.slice(0, at), tab, ...tabs.slice(at)] : [...tabs, tab];
    if (at >= 0) {
      split = true;
      activeTab = req.beside!;
    } else {
      activeTab = tab.id;
    }
  }

  function answerApproval(command: string | null) {
    const req = approvals[0];
    if (!req) return;
    approvals = approvals.slice(1);
    void invoke('agent_approval_answer', { id: req.id, command }).catch(e => notify(errorText(e)));
  }

  async function agentTabAction(sessionId: string, action: 'agent_give_back' | 'agent_interrupt') {
    try {
      await invoke(action, { sessionId });
      await refreshAgents();
    } catch (e) {
      notify(errorText(e));
    }
  }

  onMount(() => {
    if (!isTauri()) return;
    const offs = [
      listen<AgentOpenTab>('agent-open-tab', e => agentOpenTab(e.payload)),
      listen<ApprovalRequest>('agent-approval', e => {
        if (!approvals.some(a => a.id === e.payload.id)) approvals = [...approvals, e.payload];
      }),
      listen<{ id: string }>('agent-approval-closed', e => {
        approvals = approvals.filter(a => a.id !== e.payload.id);
      }),
      listen<string>('agent-flash', e => notify(e.payload, 'success')),
      listen('agent-changed', () => void refreshAgents()),
      listen<string>('goshell-menu', e => void menuAction(e.payload)),
      listen('os-screen-locked', () => {
        if (unlocked && preferences.lockOnScreenLock) void lock();
      }),
      listen<{ requestId: string; sessionId: string }>('shot-agent-request', e => void agentShotRequest(e.payload)),
    ];
    return () => offs.forEach(p => void p.then(off => off()));
  });

  /** Item menu bar macOS (src-tauri/src/macmenu.rs). */
  async function menuAction(id: string) {
    if (id === 'help') {
      helpOpen = true;
      return;
    }
    if (!unlocked) {
      notify('Buka vault terlebih dahulu.');
      return;
    }
    if (id === 'settings') navigate('settings');
    else if (id === 'updates') {
      navigate('settings');
      await tick();
      window.dispatchEvent(new CustomEvent('goshell:update-check'));
    } else if (id === 'new-terminal') openTerminal('default');
    else if (id === 'lock') void lock();
  }

  async function saveHost(draft: HostDraft) {
    const saved = await invoke<Host>('host_save', { draft });
    markTeamDirty();
    await refresh();
    notify('Host tersimpan di vault.', 'success');
    return saved;
  }

  async function deleteHost(host: Host) {
    if (
      !(await ask({
        kind: 'confirm',
        title: 'Hapus host?',
        message: `${host.label || host.hostname} akan dihapus dari vault. Sesi yang sudah terbuka tetap berjalan.`,
        danger: true,
        action: 'Hapus host',
      }))
    )
      return;
    try {
      await invoke('host_delete', { id: host.id });
      markTeamDirty();
      await refresh();
    } catch (e) {
      notify(errorText(e));
    }
  }

  async function generateKey(imported = false) {
    keyBusy = true;
    try {
      const result = await invoke(imported ? 'key_import' : 'key_generate', {
        label: keyLabel,
        passphrase: keyPassphrase || null,
      });
      if (result) {
        markTeamDirty();
        await refresh();
        dialog = null;
        notify(imported ? 'SSH key berhasil diimpor.' : 'SSH key Ed25519 berhasil dibuat.', 'success');
      }
    } catch (e) {
      notify(errorText(e));
    } finally {
      keyPassphrase = '';
      keyBusy = false;
    }
  }

  async function deleteKey(key: Key) {
    if (
      !(await ask({
        kind: 'confirm',
        title: 'Hapus SSH key?',
        message: `Koneksi yang menggunakan ${key.label} perlu memilih key lain.`,
        danger: true,
        action: 'Hapus key',
      }))
    )
      return;
    try {
      await invoke('key_delete', { id: key.id });
      markTeamDirty();
      await refresh();
    } catch (e) {
      notify(errorText(e));
    }
  }

  async function deleteKnownHost(host: KnownHost) {
    if (
      !(await ask({
        kind: 'confirm',
        title: 'Hapus fingerprint tepercaya?',
        message: `${host.host}:${host.port} akan meminta verifikasi lagi pada koneksi berikutnya. Pastikan perubahan kunci server memang sah.`,
        danger: true,
        action: 'Hapus fingerprint',
      }))
    )
      return;
    try {
      await invoke('known_host_delete', { id: host.id });
      await refresh();
    } catch (e) {
      notify(errorText(e));
    }
  }

  /** Isi snippet saat dibuka: pembanding bila sinkron mengubahnya selagi diedit. */
  let snippetOriginal: { label: string; command: string } | null = null;

  function editSnippet(snippet?: Snippet) {
    snippetOriginal = snippet ? { label: snippet.label, command: snippet.command } : null;
    snippetId = snippet?.id ?? '';
    snippetLabel = snippet?.label ?? '';
    snippetCommand = snippet?.command ?? '';
    snippetHostId = snippet?.id ? getSnippetHostScope(snippet.id) : '';
    dialog = 'snippet';
  }

  async function saveSnippet(e: SubmitEvent) {
    e.preventDefault();
    snippetBusy = true;
    try {
      let fields = { label: snippetLabel, command: snippetCommand };
      if (snippetId && snippetOriginal) {
        const latest = (await invoke<Snippet[]>('snippets_list')).find(s => s.id === snippetId);
        if (!latest) throw new Error('Snippet ini sudah dihapus dari perangkat lain.');
        fields = mergeEdit(snippetOriginal, fields, { label: latest.label, command: latest.command });
      }
      const saved = await invoke<Snippet>('snippet_save', { id: snippetId, ...fields });
      markTeamDirty();
      if (saved?.id) setSnippetHostScope(saved.id, snippetHostId);
      await refresh();
      dialog = null;
    } catch (e) {
      notify(errorText(e));
    } finally {
      snippetBusy = false;
    }
  }

  async function deleteSnippet(snippet: Snippet) {
    if (
      !(await ask({
        kind: 'confirm',
        title: 'Hapus snippet?',
        message: snippet.label,
        danger: true,
        action: 'Hapus snippet',
      }))
    )
      return;
    try {
      await invoke('snippet_delete', { id: snippet.id });
      markTeamDirty();
      await refresh();
    } catch (e) {
      notify(errorText(e));
    }
  }

  function pasteSnippet(snippet: Snippet) {
    dispatchCliCommand(snippet.command, false);
  }

  function targetTabIds(): string[] {
    if (activeBroadcast.length > 1) return activeBroadcast;
    return activeConnectedTab ? [activeConnectedTab.id] : [];
  }

  function dispatchCliRaw(sequence: string) {
    const ids = targetTabIds();
    if (!ids.length) {
      notify('Buka dan sambungkan tab terminal terlebih dahulu.');
      return;
    }
    page = 'terminal';
    for (const id of ids) {
      window.dispatchEvent(new CustomEvent('goshell:terminal-raw', { detail: { id, sequence } }));
    }
  }

  const DANGEROUS_CMD_RE =
    /(\brm\s+-[a-zA-Z]*r[a-zA-Z]*f|\bmkfs\b|\bdd\s+if=|\b(shutdown|reboot|poweroff|halt)\b|\bchmod\s+-R\s+777\s+\/|\bDROP\s+(DATABASE|TABLE)\b|:\(\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;:)/i;

  async function dispatchCliCommand(text: string, execute: boolean) {
    const ids = targetTabIds();
    if (!ids.length) {
      notify('Buka dan sambungkan tab terminal terlebih dahulu.');
      return;
    }
    const params = extractSnippetParams(text);
    if (params.length > 0) {
      const values: Record<string, string> = {};
      for (const p of params) values[p.name] = p.defaultValue;
      snippetParamModal = { command: text, execute, params, values };
      return;
    }
    if (
      execute &&
      DANGEROUS_CMD_RE.test(text) &&
      !(await ask({
        kind: 'confirm',
        title: 'Konfirmasi perintah berisiko tinggi',
        message: `Perintah ini terdeteksi berpotensi destruktif:\n\n${text.slice(0, 300)}`,
        danger: true,
        action: 'Tetap jalankan',
      }))
    ) {
      return;
    }
    page = 'terminal';
    for (const id of ids) {
      window.dispatchEvent(
        new CustomEvent('goshell:terminal-command', { detail: { id, text, execute } })
      );
    }
  }

  function submitSnippetParams(e: SubmitEvent) {
    e.preventDefault();
    const ids = targetTabIds();
    if (!snippetParamModal || !ids.length) return;
    const finalText = renderSnippetCommand(snippetParamModal.command, snippetParamModal.values);
    const exec = snippetParamModal.execute;
    snippetParamModal = null;
    page = 'terminal';
    for (const id of ids) {
      window.dispatchEvent(
        new CustomEvent('goshell:terminal-command', {
          detail: { id, text: finalText, execute: exec },
        })
      );
    }
  }

  function sendBroadcastCmd(e: SubmitEvent) {
    e.preventDefault();
    const cmd = broadcastCmd.trim();
    if (!cmd || activeBroadcast.length < 2) return;
    dispatchCliCommand(cmd, true);
    broadcastCmd = '';
  }

  async function loadAudit() {
    auditBusy = true;
    try {
      audit = await invoke('audit_list');
    } catch (e) {
      notify(errorText(e));
    } finally {
      auditBusy = false;
    }
  }

  async function backup() {
    try {
      const saved = await invoke<string | null>('vault_backup');
      if (saved) notify('Cadangan terenkripsi berhasil disimpan.', 'success');
    } catch (e) {
      notify(errorText(e));
    }
  }

  async function changePassword(e: SubmitEvent) {
    e.preventDefault();
    if (newPassword !== newRepeated) {
      notify('Konfirmasi password baru belum sama.');
      return;
    }
    if (oldKeyClouds.length) {
      notify(`Salinan di ${oldKeyClouds.join(' dan ')} masih memakai password sebelumnya. Sinkronkan dulu sampai berhasil.`);
      return;
    }
    changingPassword = true;
    try {
      const r = await invoke<{ localChanged: boolean; notPushed: string[]; helloFailed: boolean } | null>('vault_change_password', { oldPassword, newPassword });
      window.dispatchEvent(new Event('goshell:hello-changed'));
      dialog = null;
      if (r?.helloFailed)
        notify(`Password sudah diganti, tetapi konfigurasi ${isMac ? 'Touch ID' : 'Keyring'} lama gagal dihapus. Buka dengan master password baru lalu aktifkan ulang.`);
      else if (!r?.notPushed.length) notify('Master password berhasil diganti.', 'success');
      if (r?.notPushed.length) {
        // Kunci lama hanya diingat selama vault terbuka: samakan sekarang, jangan menunggu sinkron berikutnya
        oldKeyClouds = r.notPushed;
        void syncCloud(false);
      }
      if (r?.localChanged) await refresh();
    } catch (e) {
      notify(errorText(e));
      // Penggantian yang dibatalkan tetap bisa sudah menggabung perubahan dari cloud
      if (unlocked) await refresh().catch(() => {});
    } finally {
      oldPassword = '';
      newPassword = '';
      newRepeated = '';
      changingPassword = false;
    }
  }

  function keyboard(e: KeyboardEvent) {
    if (!unlocked) return;
    if (mod(e) && e.shiftKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      e.stopPropagation();
      toggleSidePanel('cli');
      return;
    }
    // Skrinsut (sama dengan Windows): Ctrl/⌘+Shift+S = terminal (fokus di terminal) / tampilan ini; +Alt = seluruh jendela
    if (mod(e) && e.shiftKey && e.code === 'KeyS') {
      e.preventDefault();
      e.stopPropagation();
      const inTerminal = (document.activeElement as HTMLElement | null)?.closest('.terminal-pane');
      void takeShot(e.altKey ? 'jendela' : inTerminal && page === 'terminal' ? 'terminal' : 'tampilan');
      return;
    }
    if (mod(e) && e.shiftKey && e.key.toLowerCase() === 'p') {
      e.preventDefault();
      e.stopPropagation();
      toggleSidePanel('snippets');
      return;
    }
    if (mod(e) && e.shiftKey && e.key.toLowerCase() === 'h') {
      e.preventDefault();
      e.stopPropagation();
      toggleSidePanel('history');
      return;
    }
    if (!document.querySelector('dialog[open]') && mod(e) && !e.shiftKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      e.stopPropagation();
      paletteSearch = '';
      dialog = 'palette';
    }
    if (mod(e) && e.shiftKey && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      e.stopPropagation();
      void lock();
    }
    if (dialog || prompt || editingHost !== undefined || document.querySelector('dialog[open]')) return;
    if (mod(e) && e.shiftKey && e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      toggleFocus();
      return;
    }
    if (mod(e) && e.key.toLowerCase() === 't') {
      e.preventDefault();
      e.stopPropagation();
      openTerminal('default');
    }
    if (mod(e) && e.key.toLowerCase() === 'w' && page === 'terminal' && activeTab) {
      e.preventDefault();
      e.stopPropagation();
      closeTab(activeTab);
    }
    if (e.ctrlKey && e.key === 'Tab' && tabs.length) {
      e.preventDefault();
      e.stopPropagation();
      const n = tabs.findIndex(t => t.id === activeTab);
      activeTab = tabs[(n + (e.shiftKey ? tabs.length - 1 : 1)) % tabs.length].id;
      page = 'terminal';
    }
    // macOS: Option+angka menghasilkan karakter khusus, jadi navigasi memakai ⌘+angka (dibaca dari e.code)
    // ⌘0 di dalam terminal adalah reset zoom font, bukan navigasi
    const inTerminal = e.target instanceof Element && !!e.target.closest('.xterm');
    const navDigit = isMac
      ? (e.metaKey && !e.shiftKey && /^Digit[0-9]$/.test(e.code) && !(inTerminal && e.code === 'Digit0') ? e.code.slice(5) : '')
      : (e.altKey && /^[0-9]$/.test(e.key) ? e.key : '');
    if (navDigit) {
      const target = nav.find(n => n.key === navDigit);
      if (target) {
        e.preventDefault();
        e.stopPropagation();
        navigate(target.id);
      }
    }
  }

  onMount(() => {
    window.addEventListener('keydown', keyboard, true);
    return () => window.removeEventListener('keydown', keyboard, true);
  });

  onMount(async () => {
    native = isTauri();
    try {
      const saved = JSON.parse(localStorage.getItem('goshell-linux-preferences') ?? 'null');
      if (saved) {
        const hl: HighlightMode = ['off', 'light', 'full'].includes(saved.highlightMode)
          ? saved.highlightMode
          : 'full';
        const tTheme: TerminalThemeId = ['dark', 'light', 'neon', 'high-contrast', 'hacker'].includes(
          saved.terminalTheme
        )
          ? saved.terminalTheme
          : saved.theme === 'light'
            ? 'light'
            : 'dark';
        preferences = {
          ...defaultPreferences,
          theme: saved.theme === 'light' ? 'light' : 'dark',
          terminalTheme: tTheme,
          fontSize: Math.min(22, Math.max(11, Number(saved.fontSize) || defaultPreferences.fontSize)),
          copyOnSelect: saved.copyOnSelect !== false,
          rightClickPaste: saved.rightClickPaste !== false,
          confirmPaste: saved.confirmPaste !== false,
          highlightMode: hl,
          autoSudo: saved.autoSudo !== false,
          idleLockMinutes: [0, 5, 15, 30, 60].includes(Number(saved.idleLockMinutes))
            ? Number(saved.idleLockMinutes)
            : 0,
          lockOnScreenLock: saved.lockOnScreenLock !== false,
          revealDurationSeconds: [15, 30, 60, 300, 900].includes(Number(saved.revealDurationSeconds))
            ? Number(saved.revealDurationSeconds)
            : 60,
          autoSyncMinutes: [0, 1, 5, 15, 30].includes(Number(saved.autoSyncMinutes))
            ? Number(saved.autoSyncMinutes)
            : 0,
        };
      }
    } catch {}
    try {
      if (native) {
        status = await invoke('app_status');
        if (status.unlocked) {
          await refresh();
          unlocked = true;
        }
      }
    } catch (e) {
      authError = errorText(e);
    } finally {
      loading = false;
    }
  });

  // Auto-Lock Vault saat Idle
  $effect(() => {
    if (!unlocked || !preferences.idleLockMinutes) return;
    let lastActivity = Date.now();
    const bump = () => {
      lastActivity = Date.now();
    };
    const events = ['mousemove', 'mousedown', 'keydown', 'wheel', 'touchstart'] as const;
    for (const ev of events) window.addEventListener(ev, bump, { passive: true });
    const limitMs = preferences.idleLockMinutes * 60_000;
    const timer = setInterval(() => {
      if (Date.now() - lastActivity >= limitMs) {
        void lock();
      }
    }, 10_000);
    return () => {
      clearInterval(timer);
      for (const ev of events) window.removeEventListener(ev, bump);
    };
  });

  $effect(() => {
    document.documentElement.dataset.theme = preferences.theme;
    localStorage.setItem('goshell-linux-preferences', JSON.stringify(preferences));
  });
</script>

{#if !unlocked}
  <main class="welcome-screen">
    <div class="welcome-top">
      <div class="brand">
        <span class="brand-mark">g<span>›</span></span>
        <strong>GoShell</strong>
        <span class="preview-label">LINUX</span>
      </div>
      <span class="welcome-platform"><Monitor size={14} />Debian · Ubuntu</span>
    </div>
    <div class="welcome-layout">
      <section class="welcome-story">
        <div class="eyebrow"><span class="status-dot"></span> RUANG KERJA ANDA, TERHUBUNG</div>
        <h1>Jarak bukan<br />batas untuk<br /><span>bekerja.</span></h1>
        <p>Terminal SSH, SFTP, database, dan kolaborasi tim.<br />Satu tempat yang tenang untuk semuanya.</p>
        <div class="welcome-features">
          <div>
            <SquareTerminal size={20} />
            <span>
              <strong>Terminal native {osName}</strong>
              <small>SSH murni russh, Bash, Zsh, SudoGuard, dan Kamus CLI.</small>
            </span>
          </div>
          <div>
            <ShieldCheck size={20} />
            <span>
              <strong>Rahasia tetap milik Anda</strong>
              <small>Vault Argon2id + XChaCha20-Poly1305 kompatibel lintas perangkat.</small>
            </span>
          </div>
          <div>
            <PanelsTopLeft size={20} />
            <span>
              <strong>Ruang untuk setiap pekerjaan</strong>
              <small>Split 4 panel, editor SFTP, 8 mesin database, dan Team E2E.</small>
            </span>
          </div>
        </div>
        <div class="welcome-decoration" aria-hidden="true">
          <div><i></i><i></i><i></i><span>~/workspace</span></div>
          <p><span>❯</span> ssh admin@prod-debian</p>
          <p class="terminal-decoration-line">Connected to possibilities<span class="cursor-block"></span></p>
        </div>
      </section>
      <section class="welcome-card">
        <img src={logo} alt="GoShell" class="welcome-logo" />
        <h2>
          {status.vaultExists
            ? 'Selamat datang kembali'
            : restoreMode
              ? 'Pulihkan vault Anda'
              : 'Selamat datang di GoShell'}
        </h2>
        <p>
          {status.vaultExists
            ? 'Buka vault untuk kembali ke koneksi Anda.'
            : restoreMode
              ? 'Pilih salinan vault dan gunakan master password-nya.'
              : 'Semua servermu, satu terminal.'}
        </p>
        {#if loading}
          <div class="auth-loading"><LoaderCircle size={22} class="spin" />Menyiapkan ruang kerja…</div>
        {:else}
          <form onsubmit={authenticate}>
            <label>
              Master password
              <PasswordField
                bind:value={password}
                autocomplete={status.vaultExists || restoreMode ? 'current-password' : 'new-password'}
                minlength={status.vaultExists || restoreMode ? 1 : 10}
                placeholder={status.vaultExists || restoreMode ? 'Masukkan master password' : 'Minimal 10 karakter'}
                required
                disabled={!native || authBusy}
              />
            </label>
            {#if !status.vaultExists && !restoreMode}
              <StrengthMeter {password} />
              <label>
                Konfirmasi password
                <PasswordField
                  bind:value={repeated}
                  autocomplete="new-password"
                  minlength={10}
                  placeholder="Ketik kembali master password"
                  required
                  disabled={!native || authBusy}
                />
              </label>
            {/if}
            {#if authError}<div class="inline-error" role="alert">{authError}</div>{/if}
            {#if !native}
              <div class="notice browser-notice">
                <Monitor size={18} />
                <span>Jalankan aplikasi desktop untuk membuat vault dan membuka koneksi. Halaman browser ini tidak mengakses perangkat Anda.</span>
              </div>
            {/if}
            <button class="button primary auth-submit" type="submit" disabled={!native || authBusy}>
              {#if authBusy}<LoaderCircle size={17} class="spin" />{:else}<LockKeyhole size={16} />{/if}
              {authBusy
                ? 'Membuka vault…'
                : status.vaultExists
                  ? 'Buka vault'
                  : restoreMode
                    ? 'Pilih dan pulihkan vault'
                    : 'Buat vault'}
              <ArrowRight size={17} />
            </button>
          </form>
          {#if native && status.vaultExists}
            <HelloControl locked onerror={message => (authError = message)} onunlock={afterHello} />
          {/if}
        {/if}
        {#if !status.vaultExists}
          <div class="auth-switch">
            {restoreMode ? 'Memulai dari awal?' : 'Sudah memiliki vault?'}
            <button
              disabled={authBusy}
              onclick={() => {
                restoreMode = !restoreMode;
                authError = '';
                password = '';
                repeated = '';
              }}
            >
              {restoreMode ? 'Buat vault baru' : 'Pulihkan cadangan'}<ArrowUpRight size={13} />
            </button>
          </div>
        {/if}
        <div class="vault-assurance">
          <ShieldCheck size={15} />
          <span>Tidak memerlukan akun. Kompatibel dengan Vault GoShell Windows & Android.</span>
        </div>
      </section>
    </div>
    <footer class="welcome-footer">
      <span>GoShell {osName} · {status.version}</span>
      <span>Dibangun untuk pekerjaan yang berarti.</span>
    </footer>
  </main>
{:else}
  <div
    class="app-shell"
    class:sidebar-collapsed={collapsed}
    class:terminal-focus-mode={focusMode && page === 'terminal'}
  >
    <aside class="sidebar">
      <div class="sidebar-brand">
        <button class="brand" onclick={() => navigate('hosts')} aria-label="GoShell beranda">
          <img src={logo} alt="" class="app-logo" />
          {#if !collapsed}
            <span class="brand-copy">
              <strong>GoShell</strong>
              <small>{osName} Client <span class="badge neutral">{status.version}</span></small>
            </span>
          {/if}
        </button>
        <button
          class="icon-button"
          aria-label="Ganti tema"
          onclick={() => (preferences.theme = preferences.theme === 'dark' ? 'light' : 'dark')}
        >
          {#if preferences.theme === 'dark'}<Sun size={15} />{:else}<Moon size={15} />{/if}
        </button>
      </div>
      <div class="quick-actions">
        <button aria-label="Pengaturan" title="Pengaturan" onclick={() => navigate('settings')}>
          <Settings2 size={17} />
        </button>
        <button aria-label="Sinkronkan cloud" title="Sinkronkan cloud" onclick={() => syncCloud()}>
          <RefreshCw size={17} />
        </button>
        <button aria-label="Kunci vault" title="Kunci vault" onclick={lock}>
          <LockKeyhole size={17} />
        </button>
        <button aria-label="Bantuan dan panduan" title="Bantuan & Panduan" onclick={() => (helpOpen = true)}>
          <HelpCircle size={17} />
        </button>
        <button
          aria-label={collapsed ? 'Perluas sidebar' : 'Ciutkan sidebar'}
          title="Ciutkan sidebar"
          onclick={() => (collapsed = !collapsed)}
        >
          <PanelLeftClose size={17} />
        </button>
      </div>
      <nav aria-label="Navigasi utama">
        {#each nav as item}
          <button
            style={`--section-color:${item.color}`}
            class:active={
              page === item.id ||
              ((page === 'recordings' || page === 'screenshots') && item.id === 'logs') ||
              (page === 'terminal' && item.id === 'hosts')
            }
            onclick={() => navigate(item.id)}
            title={item.key ? `${item.label} · ${isMac ? '⌘' : 'Alt+'}${item.key}` : item.label}
          >
            <span class="nav-icon"
              ><item.icon size={17} />{#if item.id === 'team' && collapsed && ($teamSync.pending.length || $teamSync.unseen)}<i
                  class="team-dot"
                ></i>{/if}</span
            >
            {#if !collapsed}
              <span>{item.label}</span>
              {#if item.id === 'hosts'}<span class="nav-count">{hosts.length}</span>{/if}
              {#if item.id === 'team' && $teamSync.pending.length}
                <span class="nav-count team-badge" title="Pembaruan team menunggu persetujuan"
                  >{$teamSync.pending.reduce((n, c) => n + c.items.length + (c.apiChanged ? 1 : 0), 0)}</span
                >
              {:else if item.id === 'team' && $teamSync.unseen}
                <span class="nav-count team-badge" title="Pembaruan team baru masuk">baru</span>
              {/if}
            {/if}
          </button>
        {/each}
      </nav>
      <div class="sidebar-bottom">
        <button
          class="account-link"
          class:active={page === 'account'}
          onclick={() => navigate('account')}
          title={`${accountTitle} · ${accountSubtitle}`}
        >
          <span class="profile-avatar">{accountInitial}</span>
          {#if !collapsed}
            <span><strong>{accountTitle}</strong><small>{accountSubtitle}</small></span>
            <ChevronRight size={14} />
          {/if}
        </button>
      </div>
    </aside>

    <div class="main-column">
      <div class="terminal-tabbar">
        <button class="icon-button home-tab" aria-label="Beranda" onclick={() => navigate('hosts')}>
          <Grid2X2 size={18} />
        </button>
        {#if focusMode && page === 'terminal'}
          <button
            class="focus-nav"
            onclick={() => {
              focusMode = false;
              navigate('hosts');
            }}
          >
            <Server size={14} />Vaults
          </button>
          <button class="focus-nav" onclick={() => navigate('sftp')}>
            <FolderOpen size={14} />SFTP
          </button>
        {/if}
        <button
          class="icon-button"
          class:active={activeBroadcast.length > 1}
          aria-label="Broadcast terminal"
          title="Broadcast ke sesi terpilih"
          disabled={tabs.filter(t => t.state === 'connected').length < 2}
          onclick={chooseBroadcast}
        >
          <Radio size={17} />
        </button>
        <button
          class="icon-button"
          aria-label="Informasi server"
          title="Informasi server"
          disabled={!monitoredHost}
          onclick={() => {
            monitorHost = monitorHost ? null : (monitoredHost ?? null);
            page = 'terminal';
          }}
        >
          <Activity size={17} />
        </button>
        <button
          class="icon-button"
          class:active={sidePanel === 'snippets' && page === 'terminal'}
          aria-label="Panel cepat Snippets"
          title={shortcut('Snippets Vault · Ctrl+Shift+P')}
          onclick={() => toggleSidePanel('snippets')}
        >
          <FileCode2 size={17} />
        </button>
        <button
          class="icon-button"
          class:active={sidePanel === 'history' && page === 'terminal'}
          aria-label="Panel cepat Riwayat Perintah"
          title={shortcut('Riwayat Perintah Sesi · Ctrl+Shift+H')}
          onclick={() => toggleSidePanel('history')}
        >
          <Clock3 size={17} />
        </button>
        <button
          class="icon-button"
          class:active={sidePanel === 'cli' && page === 'terminal'}
          aria-label="Panel cepat Kamus CLI"
          title={shortcut('Kamus CLI & Shortcut · Ctrl+Shift+K')}
          onclick={() => toggleSidePanel('cli')}
        >
          <BookOpen size={17} />
        </button>
        <div class="terminal-tabs" role="tablist" aria-label="Sesi terminal">
          {#each tabs as tab (tab.id)}
            <div class="session-tab" data-tab-id={tab.id} class:active={tab.id === activeTab}>
              <button
                role="tab"
                aria-selected={tab.id === activeTab}
                onclick={() => {
                  activeTab = tab.id;
                  page = 'terminal';
                }}
              >
                <span class="tab-dot" style={`background:${tab.state === 'connected' ? tab.color : 'var(--muted)'}`}></span>
                {#if agentTabs.has(tab.id)}<Bot size={12} />{/if}
                {tab.title}
                {#if tab.state === 'connecting'}<LoaderCircle size={12} class="spin" />{/if}
                {#if agentTabState.get(tab.id)}
                  {@const st = agentTabState.get(tab.id)!}
                  <span
                    class="agent-tab-mark"
                    class:running={!!st.running && !st.takenOver}
                    style={`--c:${st.takenOver ? '#F97316' : agentColor(st.agent)}`}
                    title={`Dipakai ${st.label} (${st.tabId})${st.takenOver ? ' · diambil alih pengguna' : st.running ? ` · menjalankan: ${st.running}` : ''}`}
                  >
                    <Bot size={11} />
                  </span>
                {/if}
              </button>
              {#if agentTabState.get(tab.id)?.takenOver}
                <button
                  class="tab-close"
                  title="Kembalikan tab ini ke agen"
                  aria-label="Kembalikan tab ini ke agen"
                  onclick={() => agentTabAction(tab.id, 'agent_give_back')}
                >
                  <Undo2 size={13} />
                </button>
              {:else if agentTabState.get(tab.id)?.running}
                <button
                  class="tab-close"
                  title="Batalkan perintah agen (Ctrl+C)"
                  aria-label="Batalkan perintah agen"
                  onclick={() => agentTabAction(tab.id, 'agent_interrupt')}
                >
                  <Square size={12} />
                </button>
              {/if}
              <button class="tab-close" aria-label={`Tutup ${tab.title}`} onclick={() => closeTab(tab.id)}>
                <X size={13} />
              </button>
            </div>
          {/each}
        </div>
        <button
          class="icon-button"
          aria-label="Terminal baru"
          onclick={() => {
            paletteSearch = '';
            dialog = 'palette';
          }}
        >
          <Plus size={18} />
        </button>
        <button
          class="icon-button"
          class:active={split}
          aria-label="Aktifkan split panel"
          title="Split hingga 4 terminal"
          disabled={tabs.length < 2}
          onclick={() => (split = !split)}
        >
          <PanelsTopLeft size={18} />
        </button>
        <div class="shot-button">
          <button
            class="icon-button"
            aria-label="Skrinsut"
            title={shortcut('Skrinsut (Ctrl+Shift+S) — terminal aktif atau tampilan ini; panah untuk pilihan lain')}
            disabled={shotBusy}
            onclick={() => void takeShot(page === 'terminal' && activeTab ? 'terminal' : 'tampilan')}
          >
            <Camera size={17} />
          </button>
          <button class="icon-button shot-more" aria-label="Pilihan skrinsut" onclick={() => (shotMenu = !shotMenu)}>
            <ChevronDown size={13} />
          </button>
          {#if shotMenu}
            <div class="dropdown-menu shot-menu" role="menu">
              <button role="menuitem" onclick={() => void takeShot('tampilan')}>Skrinsut tampilan ini <kbd>Ctrl⇧S</kbd></button>
              <button role="menuitem" onclick={() => void takeShot('jendela')}>Skrinsut seluruh jendela <kbd>Ctrl⇧Alt S</kbd></button>
              <button role="menuitem" disabled={!activeTab} onclick={() => void takeShot('terminal')}>Skrinsut terminal aktif</button>
              <button role="menuitem" onclick={() => void takeShot(page === 'terminal' && activeTab ? 'terminal' : 'tampilan', undefined, true)}>Salin ke clipboard</button>
              <button role="menuitem" onclick={() => openShots(false)}>Galeri skrinsut…</button>
              <button role="menuitem" onclick={() => openShots(true)}>Buat laporan…</button>
            </div>
          {/if}
        </div>
        <button
          class="icon-button"
          class:active={focusMode && page === 'terminal'}
          aria-label={focusMode ? 'Keluar mode fokus' : 'Mode fokus terminal'}
          title={shortcut('Mode fokus · Ctrl+Shift+Enter')}
          disabled={!tabs.length}
          onclick={toggleFocus}
        >
          <PanelLeftClose size={18} />
        </button>
      </div>

      {#if oldKeyClouds.length}
        <div class="notice warning" role="alert">
          <span style="flex:1">
            Master password sudah diganti, tetapi salinan di <strong>{oldKeyClouds.join(' dan ')}</strong> masih memakai password lama.
            Sedang dicoba disamakan; jangan kunci vault dulu. Bila tetap gagal, pulihkan di halaman Akun dengan mengisi password lama.
          </span>
          <button class="button small primary" disabled={cloudBusy} onclick={() => void syncCloud()}>Coba sekarang</button>
        </div>
      {/if}
      <TeamSyncBar onapply={ids => void applyTeamUpdates(ids)} ondetails={() => (teamDetails = true)} />
      <main class="workspace-content" class:terminal-page={page === 'terminal'}>
        {#if page === 'hosts'}
          <HostsPage
            {hosts}
            {tabs}
            oncreate={() => (editingHost = null)}
            onedit={editHost}
            onconnect={connectHost}
            ondelete={deleteHost}
            onduplicate={duplicateHost}
            onrefresh={refresh}
            {requestTrust}
            onerror={notify}
            onsuccess={msg => notify(msg, 'success')}
          />
        {/if}

        <div class:hidden={page !== 'terminal'} class="terminal-workspace">
          {#if activeBroadcast.length > 1}
            <div class="broadcast-bar">
              <Radio size={14} />
              <span>Broadcast ({activeBroadcast.length} sesi)</span>
              <form style="display:flex;gap:6px;flex:1;max-width:460px" onsubmit={sendBroadcastCmd}>
                <input
                  style="flex:1;height:26px;font-size:12px;font-family:monospace;padding:0 8px"
                  bind:value={broadcastCmd}
                  placeholder="Ketik perintah cepat ke semua sesi terpilih, lalu Enter…"
                />
                <button type="submit" disabled={!broadcastCmd.trim()}>Kirim</button>
              </form>
              <button type="button" onclick={chooseBroadcast}>Atur Sesi</button>
              <button type="button" onclick={() => (broadcastTargets = [])}>Hentikan</button>
            </div>
          {/if}
          {#if !tabs.length}
            <div class="terminal-empty">
              <div class="large-icon"><SquareTerminal size={33} /></div>
              <h2>Ruang untuk pekerjaan berikutnya.</h2>
              <p>Buka host SSH atau mulai dari shell lokal {osName} di perangkat ini.</p>
              <div class="terminal-launchers">
                <button class="button secondary" onclick={() => openTerminal('default')}>
                  <Terminal size={17} />Shell Sistem
                </button>
                <button class="button secondary" onclick={() => openTerminal('bash')}>
                  <Code2 size={17} />Bash
                </button>
                <button class="button secondary" onclick={() => openTerminal('zsh')}>
                  <SquareTerminal size={17} />Zsh
                </button>
              </div>
              <button class="text-button" onclick={() => navigate('hosts')}>
                Pilih host SSH<ArrowRight size={15} />
              </button>
              <div class="shortcut-hint">
                <kbd>{modLabel} T</kbd> shell lokal baru <span>·</span>
                <kbd>{modLabel} K</kbd> cari host <span>·</span>
                <kbd>{modLabel} ⇧ K</kbd> kamus CLI
              </div>
            </div>
          {:else}
            <div class="terminal-area">
              <div class="terminal-panes" class:split class:four={split && visibleTabs.length > 2}>
                {#each tabs as tab (tab.id)}
                  <TerminalPane
                    {tab}
                    {preferences}
                    broadcastTargets={activeBroadcast}
                    confirmRecording={() =>
                      ask({
                        kind: 'confirm',
                        title: 'Rekam output sesi?',
                        message:
                          'Output dapat memuat informasi sensitif. Rekaman disimpan terenkripsi di perangkat ini dan dibuka melalui halaman Logs → Rekaman.',
                        action: 'Mulai rekaman',
                      })}
                    showHeader={split && visibleTabs.length > 1}
                    active={tab.id === activeTab}
                    visible={page === 'terminal' && visibleTabs.includes(tab.id)}
                    onfocus={() => (activeTab = tab.id)}
                    onstate={state => {
                      const current = tabs.find(t => t.id === tab.id);
                      if (current) current.state = state;
                    }}
                    oncommand={cmd => pushTabHistory(tab.id, cmd)}
                    onfontsizechange={sz => (preferences.fontSize = sz)}
                    {requestTrust}
                    {confirmPaste}
                    onerror={notify}
                    onscreenshot={() => {
                      activeTab = tab.id;
                      void takeShot('terminal', tab.id);
                    }}
                  />
                {/each}
              </div>
              {#if sidePanel && page === 'terminal'}
                <TerminalSidePanel
                  activeTab={sidePanel}
                  activeHostId={activeConnectedTab?.hostId}
                  {snippets}
                  history={tabHistory[activeTab] ?? []}
                  hasActiveTerminal={!!activeConnectedTab}
                  ontabchange={t => (sidePanel = t)}
                  onclose={() => (sidePanel = null)}
                  onsendraw={dispatchCliRaw}
                  onpaste={dispatchCliCommand}
                  oncreatesnippet={() => editSnippet()}
                  onsaveassnippet={cmd => {
                    snippetId = '';
                    snippetLabel = cmd.slice(0, 48);
                    snippetCommand = cmd;
                    snippetHostId = activeConnectedTab?.hostId ?? '';
                    dialog = 'snippet';
                  }}
                  onclearhistory={() => {
                    if (activeTab) tabHistory = { ...tabHistory, [activeTab]: [] };
                  }}
                  onerror={notify}
                  onsuccess={msg => notify(msg, 'success')}
                  confirm={confirmAction}
                />
              {/if}
              {#if monitorHost && page === 'terminal' && !focusMode}
                {#key monitorHost.id}
                  <ServerInfoPanel
                    host={monitorHost}
                    onclose={() => (monitorHost = null)}
                    onerror={notify}
                    {requestTrust}
                  />
                {/key}
              {/if}
            </div>
          {/if}
        </div>

        <div class:hidden={page !== 'sftp'}>
          <SftpPage
            {hosts}
            {requestTrust}
            onerror={notify}
            onsuccess={msg => notify(msg, 'success')}
            confirm={confirmAction}
          />
        </div>
        <div class:hidden={page !== 'database'}>
          <DatabasePage {hosts} {requestTrust} onerror={notify} confirm={confirmAction} />
        </div>

        {#if page === 'api_client'}
          <ApiClientPage
            onerror={notify}
            onsuccess={msg => notify(msg, 'success')}
            confirm={confirmAction}
          />
        {/if}

        {#if page === 'team'}
          <TeamPage
            {hosts}
            {keys}
            {snippets}
            onnavigateaccount={() => navigate('account')}
            onrefreshvault={refresh}
            onteamdetails={() => (teamDetails = true)}
            onerror={notify}
            onsuccess={msg => notify(msg, 'success')}
            confirm={confirmAction}
          />
        {/if}

        {#if page === 'cli_dict'}
          <CliDictionary
            hasActiveTerminal={!!activeConnectedTab}
            onsendraw={dispatchCliRaw}
            onpaste={dispatchCliCommand}
            onerror={notify}
            onsuccess={msg => notify(msg, 'success')}
            confirm={confirmAction}
          />
        {/if}

        {#if page === 'keys' || page === 'known'}
          <div class="page-heading">
            <div>
              <div class="eyebrow">IDENTITAS DAN KEPERCAYAAN</div>
              <h1>{page === 'known' ? 'Known Hosts' : 'Keychain'}</h1>
              <p>SSH key Anda, terlindungi bersama koneksi Anda.</p>
            </div>
            <button
              class="button primary"
              onclick={() => {
                keyLabel = '';
                keyPassphrase = '';
                dialog = 'key';
              }}
            >
              <Plus size={16} />Tambahkan key
            </button>
          </div>
          <div class="page-tabs">
            <button class:active={keyTab === 'keys'} onclick={() => (keyTab = 'keys')}>
              <KeyRound size={15} />SSH keys <span>{keys.length}</span>
            </button>
            <button class:active={keyTab === 'known'} onclick={() => (keyTab = 'known')}>
              <Fingerprint size={15} />Known hosts <span>{knownHosts.length}</span>
            </button>
          </div>
          {#if keyTab === 'keys'}
            {#if !keys.length}
              <div class="empty-state panel">
                <div class="large-icon"><KeyRound size={31} /></div>
                <h2>Identitas untuk server Anda</h2>
                <p>
                  Buat key Ed25519 atau impor private key OpenSSH.<br />Private key disimpan di vault dan tidak dikirim ke antarmuka.
                </p>
                <button
                  class="button secondary"
                  onclick={() => {
                    keyLabel = '';
                    dialog = 'key';
                  }}
                >
                  <Plus size={16} />Tambahkan SSH key
                </button>
              </div>
            {:else}
              <div class="key-list">
                {#each keys as key}
                  <article class="panel key-card">
                    <div class="host-icon"><KeyRound size={21} /></div>
                    <div class="key-details">
                      <h3>
                        {key.label}<span class="badge neutral">{key.keyType}</span>
                        {#if key.teamId}<span class="badge neutral">TEAM</span>{/if}
                      </h3>
                      <code>{key.fingerprint}</code>
                    </div>
                    <button
                      class="button small secondary"
                      onclick={() =>
                        navigator.clipboard.writeText(key.publicKey).then(() => notify('Public key disalin.', 'success'))}
                    >
                      <Copy size={14} />Public key
                    </button>
                    <button class="icon-button danger-text" aria-label={`Hapus key ${key.label}`} onclick={() => deleteKey(key)}>
                      <Trash2 size={16} />
                    </button>
                  </article>
                {/each}
              </div>
            {/if}
          {:else if !knownHosts.length}
            <div class="empty-state panel">
              <div class="large-icon"><Fingerprint size={31} /></div>
              <h2>Kepercayaan dimulai saat terhubung</h2>
              <p>
                Fingerprint yang Anda setujui akan muncul di sini.<br />Aplikasi tidak mengambil berkas <code>~/.ssh/known_hosts</code> tanpa persetujuan Anda.
              </p>
            </div>
          {:else}
            <div class="panel table-panel">
              <table>
                <thead>
                  <tr><th>Server</th><th>Fingerprint</th><th>Algoritma</th><th></th></tr>
                </thead>
                <tbody>
                  {#each knownHosts as host}
                    <tr>
                      <td><strong>{host.host}</strong><span class="muted">:{host.port}</span></td>
                      <td><code>{host.fingerprint}</code></td>
                      <td>{host.algorithm}</td>
                      <td>
                        <button
                          class="icon-button danger-text"
                          aria-label={`Hapus fingerprint ${host.host}`}
                          onclick={() => deleteKnownHost(host)}
                        >
                          <Trash2 size={15} />
                        </button>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        {/if}

        {#if page === 'snippets'}
          <div class="page-heading">
            <div>
              <div class="eyebrow">PERINTAH YANG SERING DIPAKAI</div>
              <h1>Snippets</h1>
              <p>Simpan sekali. Tempel saat diperlukan.</p>
            </div>
            <button class="button primary" onclick={() => editSnippet()}><Plus size={16} />Buat snippet</button>
          </div>
          {#if !snippets.length}
            <div class="empty-state panel">
              <div class="large-icon"><FileCode2 size={31} /></div>
              <h2>Perintah penting, selalu dekat.</h2>
              <p>Simpan perintah yang sering Anda gunakan.<br />Snippet ditempel ke terminal; Anda yang menentukan kapan dijalankan.</p>
              <button class="button secondary" onclick={() => editSnippet()}><Plus size={16} />Buat snippet pertama</button>
            </div>
          {:else}
            <div class="snippet-grid">
              {#each snippets as snippet}
                <article class="panel snippet-card">
                  <div class="section-heading">
                    <h3><FileCode2 size={17} />{snippet.label}</h3>
                    <div>
                      <button class="icon-button" aria-label={`Edit ${snippet.label}`} onclick={() => editSnippet(snippet)}>
                        <Pencil size={14} />
                      </button>
                      <button
                        class="icon-button danger-text"
                        aria-label={`Hapus ${snippet.label}`}
                        onclick={() => deleteSnippet(snippet)}
                      >
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </div>
                  <pre>{snippet.command}</pre>
                  <div class="snippet-actions">
                    <button
                      class="text-button"
                      onclick={() =>
                        navigator.clipboard.writeText(snippet.command).then(() => notify('Snippet disalin.', 'success'))}
                    >
                      <Copy size={14} />Salin
                    </button>
                    <button class="button small secondary" onclick={() => pasteSnippet(snippet)}>
                      Tempel ke terminal<ArrowUpRight size={14} />
                    </button>
                  </div>
                </article>
              {/each}
            </div>
          {/if}
        {/if}

        {#if page === 'audit'}
          <div class="page-heading">
            <div>
              <div class="eyebrow">JEJAK AKTIVITAS</div>
              <h1>Audit log</h1>
              <p>Peristiwa penting dari perangkat ini. Terenkripsi dalam penyimpanan.</p>
            </div>
            <button class="button secondary" disabled={auditBusy} onclick={loadAudit}>
              <RefreshCw size={16} class={auditBusy ? 'spin' : ''} />Muat ulang
            </button>
          </div>
          {#if audit}
            <div class="notice" class:warning={!audit.verified}>
              {#if audit.verified}<ShieldCheck size={21} />{:else}<ShieldAlert size={21} />{/if}
              <div>
                <strong>{audit.verified ? 'Rantai log yang tersedia lolos verifikasi' : 'Ada masalah integritas log'}</strong>
                <span>
                  {audit.verified
                    ? 'Menampilkan hingga 500 peristiwa terbaru. Ketikan terminal tidak dicatat di sini.'
                    : audit.problems.join(' · ')}
                </span>
              </div>
            </div>
            <div class="panel table-panel">
              <table class="audit-table">
                <thead>
                  <tr><th>Waktu</th><th>Peristiwa</th><th>Target</th><th>Hasil</th></tr>
                </thead>
                <tbody>
                  {#each audit.entries as event}
                    <tr>
                      <td class="nowrap">
                        {new Date(event.ts).toLocaleString('id-ID', { dateStyle: 'short', timeStyle: 'medium' })}
                      </td>
                      <td>
                        <strong>{event.kind}</strong>
                        {#if event.detail}<small>{event.detail}</small>{/if}
                      </td>
                      <td>{event.target || '—'}</td>
                      <td>
                        <span class="badge" class:success={event.ok} class:danger={!event.ok}>
                          {event.ok ? 'Berhasil' : 'Gagal'}
                        </span>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {:else}
            <div class="compact-empty"><LoaderCircle size={22} class="spin" /><p>Memuat aktivitas…</p></div>
          {/if}
        {/if}

        {#if page === 'forwards'}<ForwardingPage {hosts} {requestTrust} onerror={notify} confirm={confirmAction} />{/if}
        {#if page === 'agent'}
          <AgentPage
            agents={agentViews}
            {tabs}
            onopen={openAgent}
            onshowtab={sid => {
              if (tabs.some(t => t.id === sid)) {
                activeTab = sid;
                page = 'terminal';
              }
            }}
            onerror={notify}
          />
        {/if}
        {#if page === 'connections'}<ConnectionsPage onconnect={openAdditional} onerror={notify} confirm={confirmAction} />{/if}
        {#if page === 'account'}<AccountPage onerror={notify} onchange={refresh} confirm={confirmAction} />{/if}
        {#if page === 'recordings'}
          <div class="page-heading">
            <div>
              <h1>Rekaman sesi</h1>
              <p>Output terminal terenkripsi di perangkat ini.</p>
            </div>
            <button class="button secondary" onclick={() => navigate('logs')}>Riwayat sesi</button>
          </div>
          <RecordingsPage onerror={notify} confirm={confirmAction} />
        {/if}
        {#if page === 'screenshots'}
          <div class="page-heading">
            <div>
              <h1>Skrinsut</h1>
              <p>Gambar layar GoShell terenkripsi di perangkat ini · bahan laporan.</p>
            </div>
            <button class="button secondary" onclick={() => navigate('logs')}>Riwayat sesi</button>
          </div>
          {#key shotsKey}
            <ScreenshotsPage
              onerror={notify}
              onsuccess={msg => notify(msg, 'success')}
              confirm={confirmAction}
              onagent={openAgent}
              reportMode={shotsReportMode}
            />
          {/key}
        {/if}
        {#if page === 'logs'}
          <div class="page-heading">
            <div>
              <h1>Logs</h1>
              <p>Riwayat koneksi SSH. Rekaman output dikelola terpisah.</p>
            </div>
            <button class="button secondary" onclick={() => navigate('recordings')}><Video size={15} />Rekaman</button>
            <button class="button secondary" onclick={() => navigate('screenshots')}><Camera size={15} />Skrinsut</button>
            <button class="button secondary" onclick={loadLogs}><RefreshCw size={15} />Muat ulang</button>
          </div>
          <div class="panel table-panel">
            <table>
              <thead>
                <tr><th>Host</th><th>Alamat</th><th>Mulai</th><th>Berakhir</th><th>Exit</th></tr>
              </thead>
              <tbody>
                {#each logs as log}
                  <tr>
                    <td>{log.host_label}</td>
                    <td><code>{hideAddresses ? '••••••••' : log.address}</code></td>
                    <td>{new Date(log.started_at).toLocaleString('id-ID')}</td>
                    <td>{log.ended_at ? new Date(log.ended_at).toLocaleString('id-ID') : 'Aktif / sesi terputus'}</td>
                    <td>{log.exit_code ?? '—'}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
            {#if !logs.length}
              <div class="compact-empty"><Clock3 size={25} /><p>Riwayat muncul setelah koneksi SSH pertama.</p></div>
            {/if}
          </div>
        {/if}

        {#if page === 'settings'}
          <div class="page-heading">
            <div>
              <div class="eyebrow">SESUAIKAN RUANG KERJA</div>
              <h1>Pengaturan</h1>
              <p>Nyaman digunakan. Jelas kendalinya.</p>
            </div>
          </div>
          <div class="settings-layout">
            <section class="panel settings-card">
              <div class="section-heading"><h3><SlidersHorizontal size={17} />Tampilan dan terminal</h3></div>
              <div class="setting-row">
                <div><strong>Tema aplikasi</strong><p>Pilih tampilan yang nyaman untuk Anda.</p></div>
                <div class="segmented">
                  <button class:active={preferences.theme === 'dark'} onclick={() => (preferences.theme = 'dark')}>
                    <Moon size={15} />Gelap
                  </button>
                  <button class:active={preferences.theme === 'light'} onclick={() => (preferences.theme = 'light')}>
                    <Sun size={15} />Terang
                  </button>
                </div>
              </div>
              <div class="setting-row">
                <div><strong>Tema terminal bawaan</strong><p>Dipakai oleh semua tab kecuali host memilih tema khusus.</p></div>
                <select aria-label="Tema terminal bawaan" bind:value={preferences.terminalTheme}>
                  <option value="dark">Gelap</option>
                  <option value="light">Terang</option>
                  <option value="neon">Neon</option>
                  <option value="high-contrast">Kontras Tinggi</option>
                  <option value="hacker">Hacker (CRT Hijau)</option>
                </select>
              </div>
              <div class="setting-row">
                <div><strong>Ukuran font terminal</strong><p>JetBrains Mono · gunakan {modLabel} +/−/0 di terminal untuk zoom cepat.</p></div>
                <div class="font-size-setting">
                  <input
                    type="range"
                    min="11"
                    max="22"
                    step="0.5"
                    bind:value={preferences.fontSize}
                    aria-label="Ukuran font terminal"
                  />
                  <span>{preferences.fontSize}px</span>
                </div>
              </div>
              <div class="setting-row">
                <div>
                  <strong>Sorot otomatis output (ccze)</strong>
                  <p>Mewarnai log error, peringatan, IP, tanggal, dan kode HTTP pada teks polos (otomatis mati di Nano/Vim/htop).</p>
                </div>
                <div class="segmented">
                  <button class:active={preferences.highlightMode === 'off'} onclick={() => (preferences.highlightMode = 'off')}>
                    Mati
                  </button>
                  <button class:active={preferences.highlightMode === 'light'} onclick={() => (preferences.highlightMode = 'light')}>
                    Ringan
                  </button>
                  <button class:active={preferences.highlightMode === 'full'} onclick={() => (preferences.highlightMode = 'full')}>
                    Lengkap
                  </button>
                </div>
              </div>
              <label class="setting-row toggle-row">
                <span>
                  <strong>Auto-Sudo (SudoGuard)</strong>
                  <p>Mengisi otomatis prompt <code>[sudo] password</code> yang sah dan meminta konfirmasi bila sesi bersarang.</p>
                </span>
                <input type="checkbox" class="switch" bind:checked={preferences.autoSudo} />
              </label>
              <label class="setting-row toggle-row">
                <span><strong>Seleksi untuk menyalin</strong><p>Teks yang diblok langsung masuk clipboard.</p></span>
                <input type="checkbox" class="switch" bind:checked={preferences.copyOnSelect} />
              </label>
              <label class="setting-row toggle-row">
                <span><strong>Klik kanan untuk menempel</strong><p>Shift+klik kanan tetap membuka menu terminal.</p></span>
                <input type="checkbox" class="switch" bind:checked={preferences.rightClickPaste} />
              </label>
              <label class="setting-row toggle-row">
                <span><strong>Konfirmasi tempel berisiko</strong><p>Periksa teks banyak baris atau karakter kontrol sebelum dikirim.</p></span>
                <input type="checkbox" class="switch" bind:checked={preferences.confirmPaste} />
              </label>
            </section>

            <section class="panel settings-card">
              <div class="section-heading"><h3><ShieldCheck size={17} />Vault dan keamanan</h3></div>
              <div class="setting-row">
                <div><strong>Cadangan terenkripsi</strong><p>Simpan salinan vault di lokasi yang Anda pilih.</p></div>
                <button class="button small secondary" onclick={backup}><ArrowDownToLine size={15} />Simpan cadangan</button>
              </div>
              <div class="setting-row">
                <div><strong>Master password</strong><p>Tutup sesi dan transfer sebelum menggantinya.</p></div>
                <button
                  class="button small secondary"
                  onclick={() => {
                    oldPassword = '';
                    newPassword = '';
                    newRepeated = '';
                    dialog = 'password';
                  }}
                >
                  Ganti password
                </button>
              </div>
              <HelloControl onerror={notify} />
              <div class="setting-row">
                <div><strong>Kunci otomatis saat idle</strong><p>Mengunci vault otomatis jika tidak ada aktivitas mouse/keyboard.</p></div>
                <select aria-label="Batas waktu kunci otomatis" bind:value={preferences.idleLockMinutes}>
                  <option value={0}>Nonaktif</option>
                  <option value={5}>Setelah 5 menit</option>
                  <option value={15}>Setelah 15 menit</option>
                  <option value={30}>Setelah 30 menit</option>
                  <option value={60}>Setelah 60 menit</option>
                </select>
              </div>
              {#if isMac}
                <div class="setting-row">
                  <div><strong>Kunci saat layar Mac dikunci</strong><p>Vault ikut terkunci saat layar dikunci (⌃⌘Q, Mac tidur, ganti pengguna). Sesi yang terbuka ditutup.</p></div>
                  <input type="checkbox" class="switch" aria-label="Kunci vault saat layar Mac dikunci" bind:checked={preferences.lockOnScreenLock} />
                </div>
              {/if}
              <div class="setting-row">
                <div><strong>Lama kata sandi terlihat</strong><p>Otomatis disembunyikan setelah verifikasi Master Password (5× salah = jeda 30 dtk).</p></div>
                <select aria-label="Durasi tampil kata sandi" bind:value={preferences.revealDurationSeconds}>
                  <option value={15}>15 detik</option>
                  <option value={30}>30 detik</option>
                  <option value={60}>1 menit</option>
                  <option value={300}>5 menit</option>
                  <option value={900}>15 menit</option>
                </select>
              </div>
              <div class="setting-row">
                <div><strong>Kunci ruang kerja</strong><p>Menutup terminal, SFTP, dan database yang terbuka.</p></div>
                <button class="button small secondary" onclick={lock}><LockKeyhole size={15} />Kunci vault</button>
              </div>
              <div class="setting-row">
                <div>
                  <strong>Riwayat ketikan tambahan</strong>
                  <p>GoShell tidak menyimpan ketikan terminal. Riwayat shell mengikuti konfigurasi shell Anda.</p>
                </div>
                <span class="badge neutral">Nonaktif</span>
              </div>
            </section>

            <section class="panel settings-card">
              <div class="section-heading"><h3><Cloud size={17} />Sinkronisasi cloud</h3></div>
              <div class="setting-row">
                <div>
                  <strong>Sinkronisasi otomatis</strong>
                  <p>Berjalan selama vault terbuka dan akun GoCloud/Drive terhubung. Konflik password memerlukan pemeriksaan di halaman Akun.</p>
                </div>
                <select aria-label="Interval sinkronisasi otomatis" bind:value={preferences.autoSyncMinutes}>
                  <option value={0}>Nonaktif</option>
                  <option value={1}>Setiap 1 menit</option>
                  <option value={5}>Setiap 5 menit</option>
                  <option value={15}>Setiap 15 menit</option>
                  <option value={30}>Setiap 30 menit</option>
                </select>
              </div>
              <TeamSyncSetting />
              <div class="setting-row">
                <div>
                  <strong>{cloudMessage}</strong>
                  <p>{lastSync ? new Date(lastSync).toLocaleString('id-ID') : 'Belum ada sinkronisasi pada sesi ini.'}</p>
                </div>
                <button class="button secondary small" disabled={cloudBusy} onclick={() => syncCloud()}>Sinkronkan</button>
              </div>
            </section>

            <X11Settings onerror={notify} />
            <UpdaterPanel onerror={notify} confirm={confirmAction} />

            <section class="panel settings-card">
              <div class="section-heading">
                <h3><Monitor size={17} />Tentang GoShell {osName}</h3>
                <div class="row-actions">
                  <button class="button secondary small" onclick={() => (helpOpen = true)}>
                    <HelpCircle size={14} />Bantuan & Panduan
                  </button>
                  <span class="badge neutral">{status.version}</span>
                </div>
              </div>
              {#if isMac}
              <p class="settings-about">
                SSH murni (<code>russh</code>), terminal lokal macOS (POSIX PTY Zsh/Bash), SFTP + editor teks, Keychain Ed25519, 8 mesin database tanpa ketergantungan OpenSSL sistem, tunnel SSH, kolaborasi Team E2E GoCloud/Nextcloud, Telnet/serial <code>/dev/cu.*</code>, X11 <code>xauth</code> & SSH agent forwarding, SudoGuard, serta Kamus CLI interaktif.
              </p>
              {:else}
              <p class="settings-about">
                SSH murni (<code>russh</code>), terminal lokal Linux (POSIX PTY Bash/Zsh), SFTP + editor teks, Keychain Ed25519, 8 mesin database tanpa ketergantungan OpenSSL sistem, tunnel SSH, kolaborasi Team E2E GoCloud/Nextcloud, Google Drive, Telnet/serial <code>/dev/tty*</code>, X11 <code>xauth</code> & SSH agent forwarding, SudoGuard, serta Kamus CLI interaktif.
              </p>
              {/if}
              <div class="data-location">
                <HardDrive size={16} />
                <div><strong>Penyimpanan aplikasi ini</strong><code>{status.dataDir}</code></div>
              </div>
              <div class="shortcut-grid">
                <span><kbd>{modLabel} K</kbd>Cari koneksi</span>
                <span><kbd>{modLabel} T</kbd>Shell lokal</span>
                <span><kbd>{modLabel} ⇧ K</kbd>Kamus CLI</span>
                <span><kbd>{modLabel} ⇧ L</kbd>Kunci vault</span>
              </div>
            </section>
          </div>
        {/if}
      </main>

      <footer class="statusbar">
        {#if updateVersion}
          <button class="cloud-status" onclick={() => navigate('settings')}>Update {updateVersion} tersedia</button>
        {/if}
        <button class="cloud-status" disabled={cloudBusy} title="Buka halaman Akun" onclick={() => navigate('account')}>
          <Cloud size={12} />{cloudMessage}
        </button>
        <span><span class="status-dot"></span>{connected ? `${connected} sesi terhubung` : 'Siap terhubung'}</span>
        <span><LockKeyhole size={11} />Vault terbuka<span class="statusbar-separator">·</span>GoShell {status.version}</span>
      </footer>
    </div>
  </div>
{/if}

{#if helpOpen}<HelpModal onclose={() => (helpOpen = false)} />{/if}
{#if snippetParamModal}
  <Modal
    title="Isi Parameter Snippet"
    subtitle="Lengkapi nilai variabel sebelum perintah dikirim ke terminal."
    onclose={() => (snippetParamModal = null)}
  >
    <form onsubmit={submitSnippetParams}>
      <div class="form-body">
        {#each snippetParamModal.params as p, idx}
          <label>
            <code>{`{{${p.name}}}`}</code>
            <input
              bind:value={snippetParamModal.values[p.name]}
              placeholder={p.defaultValue || `Nilai untuk ${p.name}`}
              data-initial-focus={idx === 0 ? true : undefined}
            />
          </label>
        {/each}
        <pre class="paste-preview">{renderSnippetCommand(snippetParamModal.command, snippetParamModal.values)}</pre>
      </div>
      <div class="modal-footer">
        <button type="button" class="button secondary" onclick={() => (snippetParamModal = null)}>Batal</button>
        <button type="submit" class="button primary">
          {snippetParamModal.execute ? 'Jalankan di Terminal' : 'Tempel ke Terminal'}
        </button>
      </div>
    </form>
  </Modal>
{/if}
{#if unlocked && approval}
  {#key approval.id}<AgentApproval request={approval} onanswer={answerApproval} />{/key}
{/if}
{#if unlocked && native}<AuthChallenge /><UpdateNotifier onavailable={v => (updateVersion = v)} />{/if}
{#if editingHost !== undefined}
  <HostEditor host={editingHost} {hosts} {keys} onsave={saveHost} onconnect={connectHost} onclose={() => (editingHost = undefined)} />
{/if}
{#if dialog === 'key'}
  <Modal
    title="Tambahkan SSH key"
    subtitle="Buat identitas baru atau gunakan key OpenSSH yang sudah ada."
    onclose={() => {
      dialog = null;
      keyPassphrase = '';
    }}
  >
    <div class="form-body">
      <label>Nama key<input bind:value={keyLabel} placeholder={isMac ? 'Contoh: MacBook kerja' : 'Contoh: Laptop Linux kerja'} maxlength="128" data-initial-focus /></label>
      <div class="notice">
        <KeyRound size={19} />
        <div><strong>Key baru menggunakan Ed25519</strong><span>Private key disimpan di dalam vault terenkripsi.</span></div>
      </div>
      <label>
        Passphrase key impor <span class="optional">jika diperlukan</span>
        <input type="password" bind:value={keyPassphrase} placeholder="Untuk private key yang sudah terenkripsi" autocomplete="new-password" />
      </label>
    </div>
    <div class="modal-footer between">
      <button class="button secondary" disabled={keyBusy} onclick={() => generateKey(true)}><Upload size={15} />Impor OpenSSH / PEM / .ppk</button>
      <button class="button primary" disabled={keyBusy} onclick={() => generateKey(false)}>
        {#if keyBusy}<LoaderCircle size={15} class="spin" />{:else}<Plus size={15} />{/if}Buat Ed25519
      </button>
    </div>
  </Modal>
{/if}
{#if dialog === 'snippet'}
  <Modal
    title={snippetId ? 'Edit snippet' : 'Buat snippet'}
    subtitle="Snippet ditempel tanpa menjalankannya secara otomatis."
    onclose={() => {
      dialog = null;
      snippetCommand = '';
    }}
  >
    <form onsubmit={saveSnippet}>
      <div class="form-body">
        <label>Nama snippet<input bind:value={snippetLabel} required maxlength="128" placeholder="Contoh: Periksa layanan" data-initial-focus /></label>
        <label>
          Cakupan server
          <select bind:value={snippetHostId}>
            <option value="">Global (Semua server)</option>
            {#each hosts as h}<option value={h.id}>{h.label || h.hostname} ({h.username}@{h.hostname})</option>{/each}
          </select>
        </label>
        <label>
          Perintah
          <textarea bind:value={snippetCommand} required rows="7" class="code-input" spellcheck="false" placeholder="systemctl status nginx"></textarea>
        </label>
      </div>
      <div class="modal-footer">
        <button class="button secondary" type="button" onclick={() => (dialog = null)}>Batal</button>
        <button class="button primary" type="submit" disabled={snippetBusy}>Simpan snippet</button>
      </div>
    </form>
  </Modal>
{/if}
{#if dialog === 'password'}
  <Modal
    title="Ganti master password"
    subtitle="Vault tetap terenkripsi selama perubahan."
    onclose={() => {
      dialog = null;
      oldPassword = '';
      newPassword = '';
      newRepeated = '';
    }}
  >
    <form onsubmit={changePassword}>
      <div class="form-body">
        <label>Password saat ini<PasswordField bind:value={oldPassword} required autocomplete="current-password" data-initial-focus /></label>
        <label>Password baru<PasswordField bind:value={newPassword} required minlength={10} autocomplete="new-password" placeholder="Minimal 10 karakter" /></label>
        <StrengthMeter password={newPassword} />
        <label>Konfirmasi password baru<PasswordField bind:value={newRepeated} required minlength={10} autocomplete="new-password" /></label>
      </div>
      <div class="modal-footer">
        <button class="button secondary" type="button" onclick={() => (dialog = null)}>Batal</button>
        <button class="button primary" type="submit" disabled={changingPassword}>Ganti password</button>
      </div>
    </form>
  </Modal>
{/if}
{#if dialog === 'palette'}
  <Modal title="Ke mana selanjutnya?" subtitle={`Cari host atau buka shell lokal ${osName}.`} onclose={() => (dialog = null)} wide>
    <div class="palette-search">
      <Search size={20} />
      <input bind:value={paletteSearch} placeholder="Cari nama atau alamat host…" aria-label="Pencarian cepat" data-initial-focus />
    </div>
    <div class="palette-results">
      {#if paletteHosts.length}
        <div class="nav-label">HOSTS</div>
        {#each paletteHosts as host}
          <button onclick={() => openTerminal('ssh', host)}>
            <div class="host-icon" style={`--host-color:${host.color}`}><Server size={17} /></div>
            <span><strong>{host.label || host.hostname}</strong><small>{host.username}@{host.hostname}</small></span>
            <ArrowUpRight size={16} />
          </button>
        {/each}
      {/if}
      <div class="nav-label">SHELL LOKAL LINUX</div>
      <button onclick={() => openTerminal('default')}>
        <Terminal size={19} />
        <span><strong>Shell Sistem ($SHELL)</strong><small>Shell interaktif bawaan akun {osName} Anda</small></span>
        <kbd>{modLabel} T</kbd>
      </button>
      <button onclick={() => openTerminal('bash')}>
        <Code2 size={19} />
        <span><strong>GNU Bash</strong><small>/bin/bash</small></span>
        <ArrowRight size={16} />
      </button>
      <button onclick={() => openTerminal('zsh')}>
        <SquareTerminal size={19} />
        <span><strong>Zsh</strong><small>/usr/bin/zsh (bila terpasang)</small></span>
        <ArrowRight size={16} />
      </button>
    </div>
  </Modal>
{/if}
{#if teamDetails}
  <TeamSyncDetails onclose={() => (teamDetails = false)} onapply={() => void applyTeamUpdates()} />
{/if}
{#if editAsk}
  <Modal
    title={`“${editAsk.label || editAsk.hostname}” punya pembaruan team`}
    subtitle="Pembaruan dari team untuk host ini belum diterapkan. Bila diedit sekarang, pembaruan itu bisa tertimpa."
    onclose={() => (editAsk = null)}
    dismissible={!$teamSync.applying}
  >
    <div class="modal-footer">
      <button class="button secondary" disabled={$teamSync.applying} onclick={() => (editAsk = null)}>Batal</button>
      <button class="button secondary" disabled={$teamSync.applying} onclick={() => void answerEditAsk(false)}>Tetap edit</button>
      <button class="button primary" disabled={$teamSync.applying} onclick={() => void answerEditAsk(true)} data-initial-focus>
        {$teamSync.applying ? 'Menyinkronkan…' : 'Sinkronkan dulu'}
      </button>
    </div>
  </Modal>
{/if}
{#if prompt}
  <Modal title={prompt.title} subtitle={prompt.message} onclose={() => finishPrompt(false)} dismissible={!promptBusy}>
    <div class="form-body">
      {#if prompt.challenge}
        <div class="fingerprint-card">
          <div><Server size={19} /><strong>{prompt.challenge.host}:{prompt.challenge.port}</strong></div>
          <span>{prompt.challenge.algorithm}</span>
          <code>{prompt.challenge.fingerprint}</code>
        </div>
        <p class="field-hint">Koneksi ditolak jika kunci berubah. Persetujuan ini hanya menyimpan fingerprint yang baru saja diterima dari server.</p>
      {/if}
      {#if prompt.detail}<pre class="paste-preview">{prompt.detail}</pre>{/if}
    </div>
    <div class="modal-footer">
      <button class="button secondary" disabled={promptBusy} onclick={() => finishPrompt(false)} data-initial-focus>Batal</button>
      <button
        class="button"
        class:primary={!prompt.danger}
        class:destructive={prompt.danger}
        disabled={promptBusy}
        onclick={() => finishPrompt(true)}
      >
        {promptBusy ? 'Memproses…' : prompt.action || 'Lanjutkan'}
      </button>
    </div>
  </Modal>
{/if}
{#if toast}
  <div class="toast" class:success={toast.type === 'success'} role={toast.type === 'error' ? 'alert' : 'status'}>
    {#if toast.type === 'success'}<Check size={18} />{:else}<ShieldAlert size={18} />{/if}
    <span>{toast.text}</span>
    <button class="icon-button" aria-label="Tutup notifikasi" onclick={() => (toast = null)}><X size={15} /></button>
  </div>
{/if}
{#if connectionChoice}
  <Modal title="Host memiliki sesi aktif" subtitle={connectionChoice.label || connectionChoice.hostname} onclose={() => (connectionChoice = null)}>
    <div class="form-body"><p>Pilih sesi yang sudah terbuka atau buat koneksi baru.</p></div>
    <div class="modal-footer">
      <button
        class="button secondary"
        onclick={() => {
          const host = connectionChoice!;
          connectionChoice = null;
          openTerminal('ssh', host);
        }}
      >
        Sesi baru
      </button>
      <button
        class="button primary"
        onclick={() => {
          activeTab = tabs.find(t => t.hostId === connectionChoice?.id && ['connecting', 'connected'].includes(t.state))?.id ?? activeTab;
          page = 'terminal';
          connectionChoice = null;
        }}
      >
        Buka sesi aktif
      </button>
    </div>
  </Modal>
{/if}
{#if dialog === 'broadcast'}
  <Modal
    title="Broadcast input terminal"
    subtitle="Setiap ketikan dan Enter akan dikirim ke semua sesi yang dipilih. Pastikan targetnya benar."
    onclose={() => (dialog = null)}
  >
    <div class="form-body">
      {#each tabs.filter(t => t.state === 'connected') as t}
        <label class="check-label">
          <input
            type="checkbox"
            checked={draftBroadcast.includes(t.id)}
            onchange={e =>
              (draftBroadcast = e.currentTarget.checked
                ? [...draftBroadcast, t.id]
                : draftBroadcast.filter(id => id !== t.id))}
          />
          {t.title} · {t.kind}
        </label>
      {/each}
      <div class="notice">Balasan otomatis terminal tidak disebarkan. Broadcast berhenti ketika Anda meninggalkan halaman terminal.</div>
    </div>
    <div class="modal-footer">
      <button
        class="button secondary"
        onclick={() => {
          broadcastTargets = [];
          dialog = null;
        }}
      >
        Nonaktifkan
      </button>
      <button
        class="button primary"
        disabled={draftBroadcast.length < 2}
        onclick={() => {
          broadcastTargets = [...draftBroadcast];
          dialog = null;
          page = 'terminal';
        }}
      >
        Aktifkan broadcast
      </button>
    </div>
  </Modal>
{/if}
