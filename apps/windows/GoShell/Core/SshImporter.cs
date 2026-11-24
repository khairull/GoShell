using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Impor massal konfigurasi host ala Termius:
/// 1) OpenSSH config (`~/.ssh/config` atau berkas sejenis) — termasuk IdentityFile & ProxyJump.
/// 2) Berkas CSV (`label,hostname,port,username,group,tags`).
/// </summary>
internal static class SshImporter
{
    public static string DefaultSshConfigPath =>
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".ssh", "config");

    private sealed class Block
    {
        public List<string> Aliases { get; } = [];
        public string? HostName { get; set; }
        public string? User { get; set; }
        public ushort? Port { get; set; }
        public string? IdentityFile { get; set; }
        public string? ProxyJump { get; set; }
        public bool ForwardAgent { get; set; }
        public bool ForwardX11 { get; set; }
    }

    public static (int HostsAdded, int KeysImported, List<string> Skipped) ImportSshConfig(AppModel model, string text, string groupName = "Impor SSH Config")
    {
        var blocks = new List<Block>();
        Block? cur = null;

        foreach (var rawLine in text.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.Length == 0 || line.StartsWith('#')) continue;
            var hashIdx = line.IndexOf(" #", StringComparison.Ordinal);
            if (hashIdx > 0) line = line[..hashIdx].Trim();

            var parts = SplitKeyVal(line);
            if (parts == null) continue;
            var (k, v) = parts.Value;

            if (k.Equals("Host", StringComparison.OrdinalIgnoreCase))
            {
                cur = new Block();
                foreach (var alias in v.Split([' ', '\t'], StringSplitOptions.RemoveEmptyEntries))
                {
                    if (!alias.Contains('*') && !alias.Contains('?') && !alias.StartsWith('!'))
                        cur.Aliases.Add(alias);
                }
                if (cur.Aliases.Count > 0) blocks.Add(cur); else cur = null;
                continue;
            }
            if (cur == null) continue;

            if (k.Equals("HostName", StringComparison.OrdinalIgnoreCase)) cur.HostName = Unquote(v);
            else if (k.Equals("User", StringComparison.OrdinalIgnoreCase)) cur.User = Unquote(v);
            else if (k.Equals("Port", StringComparison.OrdinalIgnoreCase) && ushort.TryParse(Unquote(v), out var p) && p > 0) cur.Port = p;
            else if (k.Equals("IdentityFile", StringComparison.OrdinalIgnoreCase)) cur.IdentityFile ??= ExpandHome(Unquote(v));
            else if (k.Equals("ProxyJump", StringComparison.OrdinalIgnoreCase)) cur.ProxyJump = Unquote(v).Split(',')[0].Trim();
            else if (k.Equals("ForwardAgent", StringComparison.OrdinalIgnoreCase)) cur.ForwardAgent = Unquote(v).Equals("yes", StringComparison.OrdinalIgnoreCase);
            else if (k.Equals("ForwardX11", StringComparison.OrdinalIgnoreCase)) cur.ForwardX11 = Unquote(v).Equals("yes", StringComparison.OrdinalIgnoreCase);
        }

        int added = 0, keysImported = 0;
        var skipped = new List<string>();
        var aliasToSavedId = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (var eh in model.Hosts)
        {
            if (!string.IsNullOrEmpty(eh.Label)) aliasToSavedId.TryAdd(eh.Label, eh.Id);
            aliasToSavedId.TryAdd(eh.Hostname, eh.Id);
        }

        var pendingJump = new List<(string HostId, string JumpAlias)>();

        foreach (var b in blocks)
        {
            foreach (var alias in b.Aliases)
            {
                var hostname = string.IsNullOrWhiteSpace(b.HostName) ? alias : b.HostName!;
                var port = b.Port ?? (ushort)22;
                var user = string.IsNullOrWhiteSpace(b.User) ? Environment.UserName : b.User!;

                if (model.Hosts.Any(h => h.Label.Equals(alias, StringComparison.OrdinalIgnoreCase) && h.Hostname.Equals(hostname, StringComparison.OrdinalIgnoreCase)))
                {
                    skipped.Add($"{alias} (sudah ada)");
                    continue;
                }

                string? keyId = null;
                var auth = AuthMethod.Password;
                if (!string.IsNullOrWhiteSpace(b.IdentityFile) && File.Exists(b.IdentityFile))
                {
                    try
                    {
                        var pem = File.ReadAllText(b.IdentityFile);
                        var existingKey = model.Keys.FirstOrDefault(k => k.PrivateKey.Trim() == pem.Trim());
                        if (existingKey != null)
                        {
                            keyId = existingKey.Id;
                            auth = AuthMethod.Key;
                        }
                        else
                        {
                            var kLabel = Path.GetFileNameWithoutExtension(b.IdentityFile);
                            model.ImportKey(kLabel, pem, null);
                            var newly = model.Keys.FirstOrDefault(k => k.PrivateKey.Trim() == pem.Trim());
                            if (newly != null) { keyId = newly.Id; auth = AuthMethod.Key; keysImported++; }
                        }
                    }
                    catch { /* key ber-passphrase atau format lain: biarkan user atur manual */ }
                }

                var draft = HostExt.Blank() with
                {
                    Label = alias,
                    Hostname = hostname,
                    Port = port,
                    Username = user,
                    Group = groupName,
                    Auth = auth,
                    KeyId = keyId,
                    AgentForwarding = b.ForwardAgent,
                    X11Forwarding = b.ForwardX11,
                };
                var saved = model.Save(draft);
                if (saved != null)
                {
                    added++;
                    aliasToSavedId[alias] = saved.Id;
                    if (!string.IsNullOrWhiteSpace(b.ProxyJump))
                        pendingJump.Add((saved.Id, b.ProxyJump!));
                }
                else
                {
                    skipped.Add($"{alias} (tidak valid)");
                }
            }
        }

        // Pasangkan ProxyJump pada lintasan kedua
        foreach (var (hid, jAlias) in pendingJump)
        {
            if (aliasToSavedId.TryGetValue(jAlias, out var jid) && jid != hid && model.HostById(hid) is { } h)
                model.Save(h with { JumpHostId = jid });
        }

        return (added, keysImported, skipped);
    }

    public static (int HostsAdded, List<string> Skipped) ImportCsv(AppModel model, string csvText)
    {
        int added = 0;
        var skipped = new List<string>();
        var lines = csvText.Split('\n').Select(l => l.Trim()).Where(l => l.Length > 0 && !l.StartsWith('#')).ToList();
        for (int i = 0; i < lines.Count; i++)
        {
            var cols = ParseCsvLine(lines[i]);
            if (cols.Count < 2) continue;
            // Lewati baris header
            if (i == 0 && (cols[0].Equals("label", StringComparison.OrdinalIgnoreCase) || cols[1].Equals("hostname", StringComparison.OrdinalIgnoreCase) || cols[1].Equals("host", StringComparison.OrdinalIgnoreCase)))
                continue;
            var label = cols[0].Trim();
            var hostname = cols[1].Trim();
            var port = cols.Count > 2 && ushort.TryParse(cols[2].Trim(), out var p) && p > 0 ? p : (ushort)22;
            var user = cols.Count > 3 && cols[3].Trim().Length > 0 ? cols[3].Trim() : "root";
            var grp = cols.Count > 4 && cols[4].Trim().Length > 0 ? cols[4].Trim() : "Impor CSV";
            var tags = cols.Count > 5 ? cols[5].Split([';', '|', ','], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries) : [];

            if (model.Hosts.Any(h => h.Hostname.Equals(hostname, StringComparison.OrdinalIgnoreCase) && h.Port == port && h.Username.Equals(user, StringComparison.OrdinalIgnoreCase)))
            {
                skipped.Add($"{(label.Length > 0 ? label : hostname)} (sudah ada)");
                continue;
            }
            var saved = model.Save(HostExt.Blank() with
            {
                Label = label.Length > 0 ? label : hostname,
                Hostname = hostname,
                Port = port,
                Username = user,
                Group = grp,
                Tags = tags,
            });
            if (saved != null) added++; else skipped.Add(hostname);
        }
        return (added, skipped);
    }

    private static (string Key, string Val)? SplitKeyVal(string line)
    {
        int eq = line.IndexOf('=');
        int sp = line.IndexOfAny([' ', '\t']);
        int cut = eq > 0 && (sp < 0 || eq < sp) ? eq : sp;
        if (cut <= 0) return null;
        return (line[..cut].Trim(), line[(cut + 1)..].TrimStart(' ', '\t', '='));
    }

    private static string Unquote(string s) => s.Length >= 2 && s.StartsWith('"') && s.EndsWith('"') ? s[1..^1] : s;

    private static string ExpandHome(string p)
    {
        if (p.StartsWith("~/") || p.StartsWith("~\\"))
            return Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), p[2..]);
        return p;
    }

    private static List<string> ParseCsvLine(string line)
    {
        var res = new List<string>();
        var cur = new System.Text.StringBuilder();
        bool inQuotes = false;
        for (int i = 0; i < line.Length; i++)
        {
            char c = line[i];
            if (c == '"')
            {
                if (inQuotes && i + 1 < line.Length && line[i + 1] == '"') { cur.Append('"'); i++; }
                else inQuotes = !inQuotes;
            }
            else if (c == ',' && !inQuotes)
            {
                res.Add(cur.ToString());
                cur.Clear();
            }
            else cur.Append(c);
        }
        res.Add(cur.ToString());
        return res;
    }
}
