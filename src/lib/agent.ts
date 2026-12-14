// AGEN-AI: tipe dan bantuan UI Agen AI (padanan Views/AgentPage.cs & Agent/AgentApproval.cs di Windows).

export type AgentClass = 'read_only' | 'normal' | 'sensitive' | 'uncertain' | 'dangerous' | 'interactive';

export interface AgentCatalogItem {
  id: string;
  label: string;
  program: string;
  /** Lokasi program; null bila belum terpasang. */
  path: string | null;
}

export interface AgentCatalog {
  enabled: boolean;
  bridge: boolean;
  agents: AgentCatalogItem[];
}

export interface AgentTabView {
  sessionId: string;
  tabId: string;
  busy: boolean;
  takenOver: boolean;
  running: string | null;
}

export interface AgentView {
  tokenHint: string;
  agent: string;
  label: string;
  agentTab: string | null;
  tabs: AgentTabView[];
}

export interface ApprovalRequest {
  id: string;
  agent: string;
  agentLabel: string;
  server: string;
  command: string;
  reason: string;
  class: AgentClass;
  classLabel: string;
  warning: string | null;
  /** Permintaan skrinsut (bukan perintah): daftar gambar yang diminta. */
  shots?: string[];
  title?: string;
}

export interface AgentOpenTab {
  hostId: string;
  sessionId: string;
  beside: string | null;
}

/** Warna khas tiap agen (sama dengan Windows). */
export function agentColor(agent: string): string {
  return (
    { claude: '#D97757', codex: '#10A37F', antigravity: '#4285F4' } as Record<string, string>
  )[agent] ?? '#A78BFA';
}

export function installHint(agent: string): string {
  if (agent === 'claude') return 'Pasang dari situs resmi Anthropic (perintah instal ada di dokumentasi Claude Code).';
  if (agent === 'codex') return 'Pasang Codex CLI resmi dari OpenAI, mis. npm install -g @openai/codex.';
  return 'Pasang Antigravity CLI (agy) dari situs resmi Google Antigravity.';
}

/** Lencana kelas perintah di kartu persetujuan. */
export function classBadge(c: AgentClass): { text: string; color: string } {
  switch (c) {
    case 'dangerous':
      return { text: 'BERBAHAYA', color: '#E5484D' };
    case 'sensitive':
      return { text: 'SENSITIF', color: '#F59E0B' };
    case 'uncertain':
      return { text: 'TIDAK PASTI', color: '#F97316' };
    case 'read_only':
      return { text: 'baca-saja', color: '#22C55E' };
    case 'interactive':
      return { text: 'interaktif', color: '#F97316' };
    default:
      return { text: 'normal', color: '#94A3B8' };
  }
}

/** Label & warna jenis audit `ai.*` untuk riwayat di halaman Agen AI. */
export function auditKind(kind: string): { label: string; color: string } {
  const map: Record<string, [string, string]> = {
    'ai.exec': ['dijalankan', '#22C55E'],
    'ai.denied': ['ditolak', '#E5484D'],
    'ai.interrupt': ['dibatalkan', '#F97316'],
    'ai.takeover': ['diambil alih', '#F97316'],
    'ai.release': ['dikembalikan', '#64748B'],
    'ai.kill': ['agen dihentikan', '#E5484D'],
    'ai.agent.start': ['agen dibuka', '#6366F1'],
    'ai.tab.open': ['tab server dibuka', '#3B82F6'],
  };
  const hit = map[kind];
  if (hit) return { label: hit[0], color: hit[1] };
  return { label: kind.startsWith('ai.') ? kind.slice(3) : kind, color: '#64748B' };
}

/** Bagian teknis detail audit (hash output, path socket) disembunyikan di riwayat; lengkapnya tetap di halaman Audit. */
export function auditDetail(detail: string): string {
  return detail
    .split(' · ')
    .filter(x => !/^(output [0-9a-f]{16}|socket \S+|pipe goshell-bridge-\S+)$/.test(x))
    .join(' · ');
}
