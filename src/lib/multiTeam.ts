import type { Host, TeamSummary } from './types';

export interface GroupedHost {
  key: string;
  host: Host;
  records: Host[];
  teamIds: string[];
  teamNames: string[];
  proposedTeamIds: string[];
  hasPersonal: boolean;
}

export function hostIdentityKey(h: Host): string {
  return [
    (h.label || '').trim().toLowerCase(),
    (h.username || '').trim().toLowerCase(),
    (h.hostname || '').trim().toLowerCase(),
    String(h.port || 22),
  ].join('|');
}

export function dedupeHostsByIdentity(hosts: Host[], teams: TeamSummary[]): GroupedHost[] {
  const teamName = new Map(teams.map(t => [t.id, t.name]));
  const map = new Map<string, Host[]>();
  for (const h of hosts) {
    const k = hostIdentityKey(h);
    const list = map.get(k);
    if (list) list.push(h);
    else map.set(k, [h]);
  }

  const out: GroupedHost[] = [];
  for (const [key, records] of map.entries()) {
    // Pilih record utama: prioritaskan yang punya password/key atau milik pribadi, lalu yang pertama
    const primary =
      records.find(r => !r.teamId && (r.hasPassword || r.keyId)) ??
      records.find(r => r.hasPassword || r.keyId) ??
      records.find(r => !r.teamId) ??
      records[0];

    const teamIds: string[] = [];
    const proposedTeamIds: string[] = [];
    let hasPersonal = false;
    for (const r of records) {
      if (r.teamId) {
        if (!teamIds.includes(r.teamId)) teamIds.push(r.teamId);
      } else {
        hasPersonal = true;
      }
      if (r.proposedTeamId && !proposedTeamIds.includes(r.proposedTeamId)) {
        proposedTeamIds.push(r.proposedTeamId);
      }
    }

    const teamNames = teamIds.map(id => teamName.get(id) || 'TEAM');
    out.push({
      key,
      host: primary,
      records,
      teamIds,
      teamNames,
      proposedTeamIds,
      hasPersonal,
    });
  }
  return out;
}

export interface DbConnLike {
  id: string;
  label: string;
  engine: string;
  host: string;
  port: number;
  username: string;
  database: string;
  file_path: string;
  has_password?: boolean;
  team_id?: string | null;
}

export interface GroupedDbConn<T extends DbConnLike> {
  key: string;
  conn: T;
  records: T[];
  teamIds: string[];
  teamNames: string[];
}

export function dedupeDbConnsByIdentity<T extends DbConnLike>(
  conns: T[],
  teams: TeamSummary[]
): GroupedDbConn<T>[] {
  const teamName = new Map(teams.map(t => [t.id, t.name]));
  const map = new Map<string, T[]>();
  for (const c of conns) {
    const k = [
      (c.engine || '').toLowerCase(),
      (c.label || '').trim().toLowerCase(),
      (c.username || '').trim().toLowerCase(),
      (c.host || '').trim().toLowerCase(),
      String(c.port || 0),
      (c.database || '').trim().toLowerCase(),
      (c.file_path || '').trim().toLowerCase(),
    ].join('|');
    const list = map.get(k);
    if (list) list.push(c);
    else map.set(k, [c]);
  }
  const out: GroupedDbConn<T>[] = [];
  for (const [key, records] of map.entries()) {
    const primary = records.find(r => r.has_password) ?? records[0];
    const teamIds: string[] = [];
    for (const r of records) {
      if (r.team_id && !teamIds.includes(r.team_id)) teamIds.push(r.team_id);
    }
    out.push({
      key,
      conn: primary,
      records,
      teamIds,
      teamNames: teamIds.map(id => teamName.get(id) || 'TEAM'),
    });
  }
  return out;
}
