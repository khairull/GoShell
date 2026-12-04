export interface SnippetParam {
  name: string;
  defaultValue: string;
}

const PARAM_RE = /\{\{\s*([a-zA-Z0-9_.-]+)(?:\s*=\s*([^}]*))?\s*\}\}/g;

export function extractSnippetParams(command: string): SnippetParam[] {
  const seen = new Map<string, string>();
  let m: RegExpExecArray | null;
  PARAM_RE.lastIndex = 0;
  while ((m = PARAM_RE.exec(command)) !== null) {
    const name = m[1];
    const def = (m[2] ?? '').trim();
    if (!seen.has(name)) {
      seen.set(name, def);
    }
  }
  return Array.from(seen.entries()).map(([name, defaultValue]) => ({ name, defaultValue }));
}

export function renderSnippetCommand(command: string, values: Record<string, string>): string {
  PARAM_RE.lastIndex = 0;
  return command.replace(PARAM_RE, (_full, name: string, def?: string) => {
    const chosen = values[name];
    if (chosen !== undefined && chosen !== '') return chosen;
    return (def ?? '').trim();
  });
}

const SCOPE_KEY = 'goshell-linux-snippet-scopes';

export function loadSnippetScopes(): Record<string, string> {
  try {
    const raw = localStorage.getItem(SCOPE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

export function getSnippetHostScope(snippetId: string): string {
  return loadSnippetScopes()[snippetId] ?? '';
}

export function setSnippetHostScope(snippetId: string, hostId: string) {
  if (!snippetId) return;
  try {
    const map = loadSnippetScopes();
    if (hostId) map[snippetId] = hostId;
    else delete map[snippetId];
    localStorage.setItem(SCOPE_KEY, JSON.stringify(map));
  } catch {}
}

export function snippetMatchesHost(snippetId: string, activeHostId?: string): boolean {
  const scope = getSnippetHostScope(snippetId);
  if (!scope) return true; // Global (semua server)
  return !!activeHostId && scope === activeHostId;
}
