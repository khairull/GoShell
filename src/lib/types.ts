export type Page =
  | 'hosts'
  | 'terminal'
  | 'sftp'
  | 'keys'
  | 'snippets'
  | 'database'
  | 'api_client'
  | 'team'
  | 'cli_dict'
  | 'audit'
  | 'settings'
  | 'forwards'
  | 'known'
  | 'logs'
  | 'account'
  | 'recordings'
  | 'screenshots'
  | 'connections'
  | 'agent';

export type Auth = 'password' | 'key' | 'agent';

export interface Host {
  id: string;
  label: string;
  hostname: string;
  port: number;
  username: string;
  group: string | null;
  tags: string[];
  color: string;
  auth: Auth;
  hasPassword: boolean;
  keyId: string | null;
  jumpHostId: string | null;
  agentForwarding?: boolean;
  x11Forwarding?: boolean;
  env?: { name: string; value: string }[];
  startupSnippet?: string | null;
  terminalTheme?: string | null;
  os?: string | null;
  proxy?: HostProxy | null;
  teamId?: string | null;
  proposedTeamId?: string | null;
  origin?: string | null;
  stripSecrets?: boolean;
}

export interface HostProxy {
  kind: 'socks5' | 'http';
  host: string;
  port: number;
  username: string | null;
  password?: string | null;
}

export interface HostDraft {
  advanced?: {
    agentForwarding?: boolean;
    x11Forwarding?: boolean;
    env: { name: string; value: string }[];
    startupSnippet: string | null;
    terminalTheme: string | null;
    os: string | null;
    proxy: HostProxy | null;
  };
  id?: string;
  label: string;
  hostname: string;
  port: number;
  username: string;
  group: string | null;
  tags: string[];
  color: string;
  auth: Auth;
  password?: string;
  keyId: string | null;
  jumpHostId: string | null;
}

export interface Key {
  id: string;
  label: string;
  keyType: string;
  fingerprint: string;
  publicKey: string;
  teamId?: string | null;
  proposedTeamId?: string | null;
  origin?: string | null;
  stripSecrets?: boolean;
}

export interface KnownHost {
  id: string;
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  added_at: number;
}

export interface Snippet {
  id: string;
  label: string;
  command: string;
  team_id?: string | null;
  proposed_team_id?: string | null;
  origin?: string | null;
  strip_secrets?: boolean;
  updated_at: number;
  deleted: boolean;
}

export interface Challenge {
  token: string;
  host: string;
  port: number;
  algorithm: string;
  fingerprint: string;
}

export interface ApiError {
  code: string;
  message: string;
  challenge?: Challenge;
}

export interface AppStatus {
  version: string;
  vaultExists: boolean;
  unlocked: boolean;
  dataDir: string;
  platform: string;
}

export type ShellKind =
  | 'ssh'
  | 'bash'
  | 'default'
  | 'zsh'
  | 'sh'
  | 'powershell'
  | 'cmd'
  | 'wsl'
  | 'telnet'
  | 'serial'
  | `agent:${string}`;

export interface Tab {
  terminalTheme?: string | null;
  id: string;
  title: string;
  kind: ShellKind;
  options?: {
    address?: string | null;
    port?: number | null;
    echo?: boolean;
    serial?: any;
    acknowledgeInsecure?: boolean;
  };
  hostId?: string;
  /** AGEN-AI: ID sesi tetap untuk pembukaan pertama (tab agen / tab server yang dibuka agen). */
  sessionId?: string;
  state: 'connecting' | 'connected' | 'closed' | 'error';
  color: string;
}

export type TerminalEvent =
  | { type: 'recording'; active: boolean; error: string | null }
  | { type: 'data'; seq: number; data: number[] }
  | { type: 'sudoPrompt'; reason: string }
  | { type: 'sudoNotice'; message: string }
  | { type: 'closed'; exit_code: number | null; error: string | null };

export interface FileEntry {
  name: string;
  path: string;
  isDir: boolean;
  isSymlink: boolean;
  size: number;
  modified: number;
  permissions: number;
}

export interface AuditEntry {
  seq: number;
  ts: number;
  device: string;
  kind: string;
  target: string;
  detail: string;
  ok: boolean;
}

export interface AuditReport {
  verified: boolean;
  problems: string[];
  entries: AuditEntry[];
}

export interface TransferEvent {
  id: string;
  done: number;
  total: number;
  file: string;
}

export interface Transfer extends TransferEvent {
  upload?: boolean;
  folder?: boolean;
  hostId?: string;
  state: 'paused' | 'queued' | 'running' | 'done' | 'error' | 'cancelled';
  error?: string;
}

export interface TeamSummary {
  id: string;
  name: string;
  role: 'master' | 'admin' | 'member';
  provider?: string;
  server: string;
  masterLogin: string;
  masterDisplay: string;
  epoch: number;
  memberCount: number;
  pendingProposals: number;
  keptMemberItems?: number;
}

export interface TeamMemberInfo {
  login: string;
  displayName: string;
  email: string;
  role: 'master' | 'admin' | 'member';
  status: 'pending' | 'active' | 'removed';
  addedAt: number;
  proposalCount: number;
}

export interface TeamProposalItem {
  teamId: string;
  memberLogin: string;
  memberDisplay?: string;
  kind: 'host' | 'sshkey' | 'snippet' | 'portforward' | 'database';
  recordId: string;
  label: string;
  summary: string;
  hasSecrets?: boolean;
  decision: 'pending' | 'integrated' | 'keepmember';
  updatedAt: number;
}

export interface CliCategory {
  id: string;
  label: string;
  tint: string;
}

export interface CliEntry {
  id: string;
  category: string;
  code: string;
  title: string;
  description: string;
  isShortcut: boolean;
  keystrokeSequence?: string | null;
  isCaution?: boolean;
  isCustom?: boolean;
}

export interface ServerUpdateInfo {
  manager: string;
  total: number;
  security: number;
  packages: string[];
  reboot_required: boolean;
  cache_age_secs: number | null;
  stale: boolean;
  error: string;
}

export type HighlightMode = 'off' | 'light' | 'full';

export interface GoShellHighlighter {
  process: (data: string) => string;
  setLevel: (level: HighlightMode) => void;
  reset: () => void;
}

declare global {
  interface Window {
    GoShellHighlight?: {
      create: () => GoShellHighlighter;
    };
  }
}

export type TerminalThemeId = 'dark' | 'light' | 'neon' | 'high-contrast' | 'hacker';

export interface Preferences {
  autoSyncMinutes: number;
  theme: 'dark' | 'light';
  terminalTheme: TerminalThemeId;
  fontSize: number;
  copyOnSelect: boolean;
  rightClickPaste: boolean;
  confirmPaste: boolean;
  highlightMode: HighlightMode;
  autoSudo: boolean;
  idleLockMinutes: number;
  /** macOS: kunci vault saat layar Mac dikunci (src-tauri/src/macscreen.rs) */
  lockOnScreenLock: boolean;
  revealDurationSeconds: number;
}

export const defaultPreferences: Preferences = {
  autoSyncMinutes: 0,
  theme: 'dark',
  terminalTheme: 'dark',
  fontSize: 13.5,
  copyOnSelect: true,
  rightClickPaste: true,
  confirmPaste: true,
  highlightMode: 'full',
  autoSudo: true,
  idleLockMinutes: 15,
  lockOnScreenLock: true,
  revealDurationSeconds: 60,
};

export function getRevealDurationMs(): number {
  try {
    const saved = JSON.parse(localStorage.getItem('goshell-linux-preferences') ?? 'null');
    const sec = Number(saved?.revealDurationSeconds);
    if ([15, 30, 60, 300, 900].includes(sec)) return sec * 1000;
  } catch {}
  return 60_000;
}

/** Pesan seragam ketiga platform untuk `VaultTooNew` (docs/SARAN-PRIORITAS-RANCANGAN.md §3.1); vault lokal tidak diubah. */
export const VAULT_TOO_NEW_MESSAGE =
  'Vault dibuat versi GoShell yang lebih baru — perbarui aplikasi. Vault di perangkat ini tidak diubah.';

export function errorText(error: unknown): string {
  if (typeof error === 'string') return error;
  if (error && typeof error === 'object' && 'code' in error && error.code === 'vault_too_new') {
    const detail = 'message' in error ? String(error.message) : '';
    const skema = /skema (\d+), didukung (\d+)/.exec(detail);
    return skema ? `${VAULT_TOO_NEW_MESSAGE} (skema ${skema[1]}, didukung ${skema[2]})` : VAULT_TOO_NEW_MESSAGE;
  }
  if (error && typeof error === 'object' && 'message' in error) return String(error.message);
  return 'Operasi tidak dapat diselesaikan.';
}

export function bytes(value: number): string {
  if (value < 1024) return `${value} B`;
  const unit = Math.min(3, Math.floor(Math.log(value) / Math.log(1024)));
  return `${(value / 1024 ** unit).toFixed(unit > 1 ? 1 : 0)} ${['B', 'KB', 'MB', 'GB'][unit]}`;
}
