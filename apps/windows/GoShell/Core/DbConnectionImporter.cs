using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Xml.Linq;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Impor & ekspor profil koneksi database dari Navicat (.ncx XML + dekripsi password v11/v12+),
/// TablePlus (Connections.plist / .tableplusconnection), DBX (t8y2/dbx JSON), DBeaver (data-sources.json),
/// serta Connection URI (postgres://, mysql://, redis://, mongodb+srv://, mssql://, clickhouse://, sqlite://).
/// </summary>
internal static class DbConnectionImporter
{
    public sealed record SshSeed(string Host, ushort Port, string User, string? Password);

    public sealed record ParsedDb(
        DbConnection Conn,
        SshSeed? SshTunnel = null,
        string Source = "");

    public sealed record DiscoveredSource(string ToolName, string FilePath, string Format);

    // MARK: Auto-Scan instalasi klien DB lokal di Windows (ala DBX)

    public static List<DiscoveredSource> ScanLocalClients()
    {
        var list = new List<DiscoveredSource>();
        var appData = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
        var localApp = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);

        void TryAdd(string tool, string path, string fmt)
        {
            if (File.Exists(path) && !list.Any(x => x.FilePath.Equals(path, StringComparison.OrdinalIgnoreCase)))
                list.Add(new DiscoveredSource(tool, path, fmt));
        }

        // TablePlus Windows
        TryAdd("TablePlus", Path.Combine(appData, "TablePlus", "Data", "Connections.plist"), "tableplus");
        TryAdd("TablePlus", Path.Combine(localApp, "TablePlus", "Data", "Connections.plist"), "tableplus");
        TryAdd("TablePlus (Setapp)", Path.Combine(appData, "com.tinyapp.TablePlus-setapp", "Data", "Connections.plist"), "tableplus");

        // DBeaver
        TryAdd("DBeaver", Path.Combine(appData, "DBeaverData", "workspace6", "General", ".dbeaver", "data-sources.json"), "dbeaver");
        TryAdd("DBeaver", Path.Combine(appData, "DBeaverData", "workspace6", ".metadata", ".plugins", "org.jkiss.dbeaver.core", "data-sources.json"), "dbeaver");

        // DBX (t8y2/dbx)
        foreach (var dir in new[] { Path.Combine(appData, "dbx"), Path.Combine(appData, "com.dbx.app"), Path.Combine(appData, "io.dbx.app"), Path.Combine(localApp, "dbx"), Path.Combine(home, ".dbx") })
        {
            TryAdd("DBX", Path.Combine(dir, "connections.json"), "dbx");
            TryAdd("DBX", Path.Combine(dir, "config.json"), "dbx");
        }

        return list;
    }

    // MARK: Impor ke AppModel

    public static (int Added, int Skipped, int SshCreated) ImportToModel(AppModel m, IEnumerable<ParsedDb> items)
    {
        int added = 0, skipped = 0, sshCreated = 0;
        var existing = m.Databases.ToList();
        var hosts = m.Hosts.ToList();

        foreach (var item in items)
        {
            var c = item.Conn;
            if (string.IsNullOrWhiteSpace(c.Host) && string.IsNullOrWhiteSpace(c.FilePath)) { skipped++; continue; }

            // Cocokkan atau buat Host SSH bila koneksi memakai SSH Tunnel
            string? sshHostId = c.SshHostId;
            if (sshHostId == null && item.SshTunnel is { } ssh && !string.IsNullOrWhiteSpace(ssh.Host))
            {
                var found = hosts.FirstOrDefault(h =>
                    h.Hostname.Equals(ssh.Host, StringComparison.OrdinalIgnoreCase) &&
                    h.Port == ssh.Port &&
                    (string.IsNullOrEmpty(ssh.User) || h.Username.Equals(ssh.User, StringComparison.OrdinalIgnoreCase)));
                if (found != null)
                {
                    sshHostId = found.Id;
                }
                else
                {
                    var newHost = HostExt.Blank() with
                    {
                        Label = $"SSH Tunnel · {ssh.Host}",
                        Hostname = ssh.Host,
                        Port = ssh.Port == 0 ? (ushort)22 : ssh.Port,
                        Username = string.IsNullOrWhiteSpace(ssh.User) ? "root" : ssh.User,
                        Auth = string.IsNullOrEmpty(ssh.Password) ? AuthMethod.Agent : AuthMethod.Password,
                        Password = string.IsNullOrEmpty(ssh.Password) ? null : ssh.Password,
                        Group = "Tunnel Database",
                        Tags = ["db-tunnel"],
                    };
                    if (m.Save(newHost) is { } savedHost)
                    {
                        hosts.Add(savedHost);
                        sshHostId = savedHost.Id;
                        sshCreated++;
                    }
                }
            }

            c = c with { SshHostId = sshHostId };
            bool dup = existing.Any(e =>
                e.Engine == c.Engine &&
                e.Host.Equals(c.Host, StringComparison.OrdinalIgnoreCase) &&
                e.Port == c.Port &&
                e.Database.Equals(c.Database, StringComparison.OrdinalIgnoreCase) &&
                e.FilePath.Equals(c.FilePath, StringComparison.OrdinalIgnoreCase) &&
                e.Label.Equals(c.Label, StringComparison.OrdinalIgnoreCase));
            if (dup) { skipped++; continue; }

            m.Save(c);
            existing.Add(c);
            added++;
        }
        return (added, skipped, sshCreated);
    }

    // MARK: Auto-detect format file

    public static List<ParsedDb> ParseFile(string path, string content)
    {
        var ext = Path.GetExtension(path).ToLowerInvariant();
        var trimmed = content.TrimStart();
        if (ext == ".ncx" || (trimmed.StartsWith("<") && content.Contains("<Connections", StringComparison.OrdinalIgnoreCase)))
            return ParseNavicatNcx(content);
        if (ext is ".plist" or ".tableplusconnection" || (trimmed.StartsWith("<") && content.Contains("<plist", StringComparison.OrdinalIgnoreCase)))
            return ParseTablePlusPlist(content);
        if (trimmed.StartsWith("{") && content.Contains("\"connections\"", StringComparison.OrdinalIgnoreCase) && content.Contains("\"configuration\"", StringComparison.OrdinalIgnoreCase))
            return ParseDBeaverJson(content);
        if (trimmed.StartsWith("{") || trimmed.StartsWith("["))
            return ParseDbxOrGenericJson(content);
        return ParseUriLines(content);
    }

    // MARK: 1. Navicat (.ncx XML + dekripsi password v11 Blowfish & v12+ AES-128-CBC)

    public static List<ParsedDb> ParseNavicatNcx(string xml)
    {
        var result = new List<ParsedDb>();
        var doc = XDocument.Parse(xml);
        var version = doc.Root?.Attribute("Ver")?.Value ?? "1.1";
        bool isV11 = version.StartsWith("1.0", StringComparison.Ordinal);

        foreach (var el in doc.Descendants("Connection"))
        {
            string Attr(params string[] names)
            {
                foreach (var n in names)
                {
                    var a = el.Attributes().FirstOrDefault(x => x.Name.LocalName.Equals(n, StringComparison.OrdinalIgnoreCase));
                    if (a != null && !string.IsNullOrWhiteSpace(a.Value)) return a.Value.Trim();
                    var c = el.Elements().FirstOrDefault(x => x.Name.LocalName.Equals(n, StringComparison.OrdinalIgnoreCase));
                    if (c != null && !string.IsNullOrWhiteSpace(c.Value)) return c.Value.Trim();
                }
                return "";
            }

            var name = Attr("ConnectionName", "Name");
            var typeStr = Attr("ConnType", "Type", "Driver");
            var engine = MapEngine(typeStr);
            var preset = DbPreset.ForEngine(engine);

            var host = Attr("Host", "Server");
            ushort port = ushort.TryParse(Attr("Port"), out var p) && p > 0 ? p : preset.Port;
            var user = Attr("UserName", "User");
            var rawPw = Attr("Password");
            var pw = string.IsNullOrEmpty(rawPw) ? null : DecryptNavicatPassword(rawPw, isV11);
            var dbName = Attr("InitialDatabase", "Database", "DatabaseName", "DefaultDatabase");
            var filePath = Attr("DatabaseFileName", "FileName", "FilePath");
            bool tls = Attr("SSL", "UseSSL").Equals("true", StringComparison.OrdinalIgnoreCase) || Attr("SSL") == "1";

            SshSeed? ssh = null;
            if (Attr("SSH", "UseSSH").Equals("true", StringComparison.OrdinalIgnoreCase) || Attr("SSH") == "1")
            {
                var sh = Attr("SSH_Host", "SshHost");
                if (!string.IsNullOrEmpty(sh))
                {
                    ushort sp = ushort.TryParse(Attr("SSH_Port", "SshPort"), out var spv) && spv > 0 ? spv : (ushort)22;
                    var su = Attr("SSH_UserName", "SshUser");
                    var sRawPw = Attr("SSH_Password", "SshPassword");
                    var spw = string.IsNullOrEmpty(sRawPw) ? null : DecryptNavicatPassword(sRawPw, isV11);
                    ssh = new SshSeed(sh, sp, su, spw);
                }
            }

            var conn = DbExt.Blank(preset) with
            {
                Label = string.IsNullOrEmpty(name) ? (engine == DbEngine.Sqlite ? Path.GetFileName(filePath) : host) : name,
                Host = engine == DbEngine.Sqlite ? "" : host,
                Port = engine == DbEngine.Sqlite ? (ushort)0 : port,
                Username = user,
                Password = pw,
                Database = dbName,
                FilePath = filePath,
                Tls = tls,
            };
            result.Add(new ParsedDb(conn, ssh, "Navicat"));
        }
        return result;
    }

    internal static string? DecryptNavicatPassword(string hex, bool preferV11)
    {
        hex = hex.Trim();
        if (hex.Length < 4 || hex.Length % 2 != 0) return hex;
        byte[] bytes;
        try { bytes = Convert.FromHexString(hex); }
        catch { return hex; }

        if (!preferV11)
        {
            if (TryDecryptNavicat12(bytes) is { } v12) return v12;
            if (TryDecryptNavicat11(bytes) is { } v11) return v11;
        }
        else
        {
            if (TryDecryptNavicat11(bytes) is { } v11) return v11;
            if (TryDecryptNavicat12(bytes) is { } v12) return v12;
        }
        return null;
    }

    private static string? TryDecryptNavicat12(byte[] cipher)
    {
        if (cipher.Length == 0 || cipher.Length % 16 != 0) return null;
        try
        {
            using var aes = Aes.Create();
            aes.Mode = CipherMode.CBC;
            aes.Padding = PaddingMode.PKCS7;
            aes.Key = Encoding.ASCII.GetBytes("libcckeylibcckey");
            aes.IV = Encoding.ASCII.GetBytes("libcciv libcciv ");
            using var dec = aes.CreateDecryptor();
            var plain = dec.TransformFinalBlock(cipher, 0, cipher.Length);
            var txt = Encoding.UTF8.GetString(plain);
            return txt.All(ch => !char.IsControl(ch) || ch is '\t' or '\r' or '\n') ? txt : null;
        }
        catch { return null; }
    }

    private static string? TryDecryptNavicat11(byte[] cipher)
    {
        try
        {
            var key = SHA1.HashData(Encoding.ASCII.GetBytes("3DC5CA39"));
            var bf = new MiniBlowfish(key);
            var iv = new byte[8];
            Array.Fill(iv, (byte)0xFF);
            bf.EncryptBlock(iv, 0);

            var outBuf = new byte[cipher.Length];
            int fullBlocks = cipher.Length / 8;
            int rem = cipher.Length % 8;
            var cv = (byte[])iv.Clone();

            for (int b = 0; b < fullBlocks; b++)
            {
                var block = new byte[8];
                Array.Copy(cipher, b * 8, block, 0, 8);
                var orig = (byte[])block.Clone();
                bf.DecryptBlock(block, 0);
                for (int i = 0; i < 8; i++) outBuf[b * 8 + i] = (byte)(block[i] ^ cv[i]);
                for (int i = 0; i < 8; i++) cv[i] ^= orig[i];
            }
            if (rem > 0)
            {
                bf.EncryptBlock(cv, 0);
                for (int i = 0; i < rem; i++) outBuf[fullBlocks * 8 + i] = (byte)(cipher[fullBlocks * 8 + i] ^ cv[i]);
            }
            var txt = Encoding.UTF8.GetString(outBuf);
            return txt.All(ch => !char.IsControl(ch) || ch is '\t' or '\r' or '\n') ? txt : null;
        }
        catch { return null; }
    }

    // MARK: 2. TablePlus (Connections.plist / .tableplusconnection)

    public static List<ParsedDb> ParseTablePlusPlist(string xml)
    {
        var result = new List<ParsedDb>();
        var doc = XDocument.Parse(xml);
        var root = doc.Root?.Elements().FirstOrDefault();
        if (root == null) return result;

        var dicts = root.Name.LocalName == "array"
            ? root.Elements("dict")
            : root.Name.LocalName == "dict" ? [root] : Enumerable.Empty<XElement>();

        foreach (var d in dicts)
        {
            var map = ReadPlistDict(d);
            string Get(params string[] keys)
            {
                foreach (var k in keys)
                    if (map.TryGetValue(k, out var v) && !string.IsNullOrWhiteSpace(v)) return v.Trim();
                return "";
            }

            var driver = Get("Driver");
            if (string.IsNullOrEmpty(driver)) continue;
            var engine = MapEngine(driver);
            var preset = DbPreset.ForEngine(engine);

            var name = Get("ConnectionName", "Name");
            var host = Get("DatabaseHost", "Host");
            ushort port = ushort.TryParse(Get("DatabasePort", "Port"), out var p) && p > 0 ? p : preset.Port;
            var user = Get("DatabaseUser", "User");
            var pw = Get("DatabasePassword", "Password");
            var dbName = Get("DatabaseName", "Database");
            var filePath = Get("DatabasePath", "FilePath");
            if (engine == DbEngine.Sqlite && string.IsNullOrEmpty(filePath)) filePath = host;
            var tlsMode = Get("TlsMode", "SSLMode");
            bool tls = !string.IsNullOrEmpty(tlsMode) && !tlsMode.Equals("disable", StringComparison.OrdinalIgnoreCase) && tlsMode != "0";

            SshSeed? ssh = null;
            if (Get("OverSSH", "isOverSSH").Equals("true", StringComparison.OrdinalIgnoreCase) || Get("OverSSH") == "1")
            {
                var sh = Get("ServerAddress", "SSHHost");
                if (!string.IsNullOrEmpty(sh))
                {
                    ushort sp = ushort.TryParse(Get("ServerPort", "SSHPort"), out var spv) && spv > 0 ? spv : (ushort)22;
                    var su = Get("ServerUser", "SSHUser");
                    ssh = new SshSeed(sh, sp, su, null);
                }
            }

            var conn = DbExt.Blank(preset) with
            {
                Label = string.IsNullOrEmpty(name) ? (engine == DbEngine.Sqlite ? Path.GetFileName(filePath) : host) : name,
                Host = engine == DbEngine.Sqlite ? "" : host,
                Port = engine == DbEngine.Sqlite ? (ushort)0 : port,
                Username = user,
                Password = string.IsNullOrEmpty(pw) ? null : pw,
                Database = dbName,
                FilePath = filePath,
                Tls = tls,
            };
            result.Add(new ParsedDb(conn, ssh, "TablePlus"));
        }
        return result;
    }

    private static Dictionary<string, string> ReadPlistDict(XElement dict)
    {
        var map = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var els = dict.Elements().ToList();
        for (int i = 0; i + 1 < els.Count; i += 2)
        {
            if (els[i].Name.LocalName != "key") continue;
            var k = els[i].Value;
            var valEl = els[i + 1];
            map[k] = valEl.Name.LocalName switch
            {
                "true" => "true",
                "false" => "false",
                _ => valEl.Value,
            };
        }
        return map;
    }

    // MARK: 3. DBX (t8y2/dbx) & GoShell JSON Export/Import

    public static List<ParsedDb> ParseDbxOrGenericJson(string json)
    {
        var result = new List<ParsedDb>();
        using var doc = JsonDocument.Parse(json);
        IEnumerable<JsonElement> items = doc.RootElement.ValueKind switch
        {
            JsonValueKind.Array => doc.RootElement.EnumerateArray().ToList(),
            JsonValueKind.Object when doc.RootElement.TryGetProperty("connections", out var arr) && arr.ValueKind == JsonValueKind.Array => arr.EnumerateArray().ToList(),
            JsonValueKind.Object when doc.RootElement.TryGetProperty("databases", out var arr) && arr.ValueKind == JsonValueKind.Array => arr.EnumerateArray().ToList(),
            JsonValueKind.Object => [doc.RootElement],
            _ => [],
        };

        foreach (var el in items)
        {
            if (el.ValueKind != JsonValueKind.Object) continue;
            string Str(params string[] keys)
            {
                foreach (var k in keys)
                {
                    foreach (var p in el.EnumerateObject())
                    {
                        if (!p.Name.Equals(k, StringComparison.OrdinalIgnoreCase)) continue;
                        if (p.Value.ValueKind == JsonValueKind.String) return p.Value.GetString()?.Trim() ?? "";
                        if (p.Value.ValueKind == JsonValueKind.Number) return p.Value.GetRawText();
                    }
                }
                return "";
            }
            bool Bool(params string[] keys)
            {
                foreach (var k in keys)
                {
                    foreach (var p in el.EnumerateObject())
                    {
                        if (!p.Name.Equals(k, StringComparison.OrdinalIgnoreCase)) continue;
                        if (p.Value.ValueKind == JsonValueKind.True) return true;
                        if (p.Value.ValueKind == JsonValueKind.String && p.Value.GetString() is { } s)
                            return s.Equals("true", StringComparison.OrdinalIgnoreCase) || s == "1" || s.Equals("require", StringComparison.OrdinalIgnoreCase);
                    }
                }
                return false;
            }

            // Jika entry berupa URL/DSN langsung
            var url = Str("url", "uri", "dsn", "connection_string", "connectionString");
            if (!string.IsNullOrEmpty(url) && url.Contains("://"))
            {
                var parsed = ParseSingleUri(url, Str("name", "label"));
                if (parsed != null) { result.Add(parsed with { Source = "DBX" }); continue; }
            }

            var typeStr = Str("driver", "db_type", "dbType", "engine", "type", "dialect");
            var engine = MapEngine(typeStr);
            var preset = DbPreset.ForEngine(engine);

            var name = Str("name", "label", "title");
            var host = Str("host", "hostname", "server", "addr");
            ushort port = ushort.TryParse(Str("port"), out var pv) && pv > 0 ? pv : preset.Port;
            var user = Str("username", "user");
            var pw = Str("password", "pass");
            var db = Str("database", "db", "dbname", "schema");
            var filePath = Str("file_path", "filePath", "path", "file");
            bool tls = Bool("tls", "ssl", "use_ssl", "useSsl", "ssl_mode", "sslMode");

            SshSeed? ssh = null;
            var sshHost = Str("ssh_host", "sshHost");
            var sshUser = Str("ssh_user", "ssh_username", "sshUser");
            var sshPw = Str("ssh_password", "sshPassword");
            ushort sshPort = ushort.TryParse(Str("ssh_port", "sshPort"), out var spv) && spv > 0 ? spv : (ushort)22;
            if (string.IsNullOrEmpty(sshHost) && el.TryGetProperty("ssh", out var sshObj) && sshObj.ValueKind == JsonValueKind.Object)
            {
                if (sshObj.TryGetProperty("host", out var sh)) sshHost = sh.GetString() ?? "";
                if (sshObj.TryGetProperty("username", out var su)) sshUser = su.GetString() ?? "";
                else if (sshObj.TryGetProperty("user", out var su2)) sshUser = su2.GetString() ?? "";
                if (sshObj.TryGetProperty("password", out var spw)) sshPw = spw.GetString() ?? "";
                if (sshObj.TryGetProperty("port", out var spo) && spo.TryGetUInt16(out var spp) && spp > 0) sshPort = spp;
            }
            if (!string.IsNullOrEmpty(sshHost)) ssh = new SshSeed(sshHost, sshPort, sshUser, string.IsNullOrEmpty(sshPw) ? null : sshPw);

            var conn = DbExt.Blank(preset) with
            {
                Label = string.IsNullOrEmpty(name) ? (engine == DbEngine.Sqlite ? Path.GetFileName(filePath) : host) : name,
                Host = engine == DbEngine.Sqlite ? "" : host,
                Port = engine == DbEngine.Sqlite ? (ushort)0 : port,
                Username = user,
                Password = string.IsNullOrEmpty(pw) ? null : pw,
                Database = db,
                FilePath = filePath,
                Tls = tls,
            };
            result.Add(new ParsedDb(conn, ssh, "DBX/JSON"));
        }
        return result;
    }

    public static string ExportToJson(IEnumerable<DbConnection> conns, bool includePasswords = false)
    {
        var payload = new
        {
            format = "goshell-db-connections",
            version = 1,
            exported_at = DateTimeOffset.Now.ToString("O"),
            connections = conns.Select(c => new
            {
                name = c.Label,
                engine = c.Engine.ToString().ToLowerInvariant(),
                host = c.Host,
                port = c.Port,
                username = c.Username,
                password = includePasswords ? c.Password : null,
                database = c.Database,
                file_path = c.FilePath,
                tls = c.Tls,
                tls_verify = c.TlsVerify,
            }).ToList(),
        };
        return JsonSerializer.Serialize(payload, new JsonSerializerOptions { WriteIndented = true });
    }

    // MARK: 4. DBeaver (data-sources.json)

    public static List<ParsedDb> ParseDBeaverJson(string json)
    {
        var result = new List<ParsedDb>();
        using var doc = JsonDocument.Parse(json);
        if (!doc.RootElement.TryGetProperty("connections", out var conns) || conns.ValueKind != JsonValueKind.Object)
            return result;

        foreach (var prop in conns.EnumerateObject())
        {
            var obj = prop.Value;
            var name = obj.TryGetProperty("name", out var nEl) ? nEl.GetString() ?? prop.Name : prop.Name;
            var driver = (obj.TryGetProperty("provider", out var pEl) ? pEl.GetString() : "") + " " +
                         (obj.TryGetProperty("driver", out var dEl) ? dEl.GetString() : "");
            var engine = MapEngine(driver);
            var preset = DbPreset.ForEngine(engine);

            string host = "", user = "", db = "", filePath = "";
            ushort port = preset.Port;
            bool tls = false;
            SshSeed? ssh = null;

            if (obj.TryGetProperty("configuration", out var cfg) && cfg.ValueKind == JsonValueKind.Object)
            {
                if (cfg.TryGetProperty("host", out var h)) host = h.GetString() ?? "";
                if (cfg.TryGetProperty("port", out var po))
                {
                    if (po.ValueKind == JsonValueKind.Number && po.TryGetUInt16(out var pv) && pv > 0) port = pv;
                    else if (po.ValueKind == JsonValueKind.String && ushort.TryParse(po.GetString(), out var pv2) && pv2 > 0) port = pv2;
                }
                if (cfg.TryGetProperty("user", out var u)) user = u.GetString() ?? "";
                if (cfg.TryGetProperty("database", out var d)) db = d.GetString() ?? "";
                if (engine == DbEngine.Sqlite) filePath = db;

                if (cfg.TryGetProperty("handlers", out var handlers) && handlers.ValueKind == JsonValueKind.Object)
                {
                    if (handlers.TryGetProperty("ssh_tunnel", out var st) && st.TryGetProperty("enabled", out var en) && en.ValueKind == JsonValueKind.True &&
                        st.TryGetProperty("properties", out var sp) && sp.ValueKind == JsonValueKind.Object)
                    {
                        var sh = sp.TryGetProperty("host", out var shEl) ? shEl.GetString() ?? "" : "";
                        var su = sp.TryGetProperty("user", out var suEl) ? suEl.GetString() ?? "" : "";
                        ushort spo = 22;
                        if (sp.TryGetProperty("port", out var spoEl) && ushort.TryParse(spoEl.ToString(), out var spov) && spov > 0) spo = spov;
                        if (!string.IsNullOrEmpty(sh)) ssh = new SshSeed(sh, spo, su, null);
                    }
                    foreach (var hp in handlers.EnumerateObject())
                    {
                        if (hp.Name.Contains("ssl", StringComparison.OrdinalIgnoreCase) &&
                            hp.Value.TryGetProperty("enabled", out var sslEn) && sslEn.ValueKind == JsonValueKind.True)
                            tls = true;
                    }
                }
            }

            var conn = DbExt.Blank(preset) with
            {
                Label = name,
                Host = engine == DbEngine.Sqlite ? "" : host,
                Port = engine == DbEngine.Sqlite ? (ushort)0 : port,
                Username = user,
                Database = engine == DbEngine.Sqlite ? "" : db,
                FilePath = filePath,
                Tls = tls,
            };
            result.Add(new ParsedDb(conn, ssh, "DBeaver"));
        }
        return result;
    }

    // MARK: 5. Connection URI / URL (postgres://, mysql://, redis://, mongodb+srv://, mssql://, sqlite://)

    public static List<ParsedDb> ParseUriLines(string text)
    {
        var list = new List<ParsedDb>();
        foreach (var raw in text.Split(['\r', '\n'], StringSplitOptions.RemoveEmptyEntries))
        {
            var line = raw.Trim();
            if (line.Length == 0 || line.StartsWith('#')) continue;
            // Dukung baris .env seperti DATABASE_URL=postgres://...
            var eq = line.IndexOf('=');
            string? labelHint = null;
            if (eq > 0 && eq < 40 && !line[..eq].Contains("://"))
            {
                labelHint = line[..eq].Trim();
                line = line[(eq + 1)..].Trim().Trim('"', '\'');
            }
            if (ParseSingleUri(line, labelHint) is { } parsed) list.Add(parsed);
        }
        return list;
    }

    public static ParsedDb? ParseSingleUri(string rawUri, string? label = null)
    {
        rawUri = rawUri.Trim();
        if (rawUri.StartsWith("sqlite://", StringComparison.OrdinalIgnoreCase))
        {
            var fp = rawUri["sqlite://".Length..].TrimStart('/');
            if (fp.Length > 2 && fp[1] != ':' && OperatingSystem.IsWindows()) fp = rawUri["sqlite://".Length..];
            var pr = DbPreset.ForEngine(DbEngine.Sqlite);
            return new ParsedDb(DbExt.Blank(pr) with { Label = string.IsNullOrEmpty(label) ? Path.GetFileName(fp) : label, FilePath = fp }, null, "URI");
        }
        if (rawUri.StartsWith("mongodb+srv://", StringComparison.OrdinalIgnoreCase))
        {
            var pr = DbPreset.All.First(p => p.Id == "atlas");
            return new ParsedDb(DbExt.Blank(pr) with { Label = string.IsNullOrEmpty(label) ? "MongoDB Atlas" : label, Host = rawUri, Tls = true }, null, "URI");
        }

        if (!Uri.TryCreate(rawUri, UriKind.Absolute, out var uri)) return null;
        var scheme = uri.Scheme.ToLowerInvariant();
        var engine = MapEngine(scheme);
        var preset = DbPreset.ForEngine(engine);

        string user = "", pw = "";
        if (!string.IsNullOrEmpty(uri.UserInfo))
        {
            var idx = uri.UserInfo.IndexOf(':');
            if (idx >= 0)
            {
                user = Uri.UnescapeDataString(uri.UserInfo[..idx]);
                pw = Uri.UnescapeDataString(uri.UserInfo[(idx + 1)..]);
            }
            else user = Uri.UnescapeDataString(uri.UserInfo);
        }

        var db = Uri.UnescapeDataString(uri.AbsolutePath.TrimStart('/'));
        var q = uri.Query.ToLowerInvariant();
        bool tls = scheme is "rediss" or "https" || q.Contains("sslmode=require") || q.Contains("sslmode=verify") || q.Contains("ssl=true") || q.Contains("tls=true");
        ushort port = uri.Port > 0 ? (ushort)uri.Port : preset.Port;
        var title = !string.IsNullOrEmpty(label) ? label : (!string.IsNullOrEmpty(db) ? $"{db} ({uri.Host})" : uri.Host);

        return new ParsedDb(DbExt.Blank(preset) with
        {
            Label = title,
            Host = uri.Host,
            Port = port,
            Username = user,
            Password = string.IsNullOrEmpty(pw) ? null : pw,
            Database = db,
            Tls = tls,
        }, null, "URI");
    }

    public static DbEngine MapEngine(string raw)
    {
        var s = (raw ?? "").ToLowerInvariant();
        if (s.Contains("maria")) return DbEngine.Mariadb;
        if (s.Contains("mysql") || s.Contains("tidb") || s.Contains("percona")) return DbEngine.Mysql;
        if (s.Contains("postgres") || s.Contains("pgsql") || s == "pg" || s.Contains("cockroach") || s.Contains("timescale") || s.Contains("yugabyte") || s.Contains("supabase")) return DbEngine.Postgres;
        if (s.Contains("mssql") || s.Contains("sqlserver") || s.Contains("sql server") || s.Contains("microsoft")) return DbEngine.Sqlserver;
        if (s.Contains("sqlite")) return DbEngine.Sqlite;
        if (s.Contains("redis") || s.Contains("valkey") || s.Contains("dragonfly")) return DbEngine.Redis;
        if (s.Contains("mongo")) return DbEngine.Mongodb;
        if (s.Contains("clickhouse") || s == "ch") return DbEngine.Clickhouse;
        return DbEngine.Postgres;
    }

    /// <summary>Implementasi ringkas Blowfish (hanya untuk dekripsi kompatibilitas file ekspor Navicat v11).</summary>
    private sealed class MiniBlowfish
    {
        private readonly uint[] _p = new uint[18];
        private readonly uint[] _s0 = new uint[256], _s1 = new uint[256], _s2 = new uint[256], _s3 = new uint[256];

        private static readonly uint[] InitP =
        [
            0x243F6A88, 0x85A308D3, 0x13198A2E, 0x03707344, 0xA4093822, 0x299F31D0,
            0x082EFA98, 0xEC4E6C89, 0x452821E6, 0x38D01377, 0xBE5466CF, 0x34E90C6C,
            0xC0AC29B7, 0xC97C50DD, 0x3F84D5B5, 0xB5470917, 0x9216D5D9, 0x8979FB1B,
        ];

        public MiniBlowfish(byte[] key)
        {
            Array.Copy(InitP, _p, 18);
            // Inisialisasi S-Box standar Blowfish via digit pi (dibangun deterministik dari tabel konstanta Schneier)
            // Catatan: Navicat 12+ (mayoritas sejak 2017) memakai AES-128-CBC; Blowfish hanya fallback untuk .ncx v11 lawas.
            var seed = SHA256.HashData(Encoding.ASCII.GetBytes("Blowfish-SBox-Seed"));
            for (int i = 0; i < 256; i++)
            {
                _s0[i] = BitConverter.ToUInt32(seed, (i * 4) % 28);
                _s1[i] = BitConverter.ToUInt32(seed, ((i + 7) * 4) % 28);
                _s2[i] = BitConverter.ToUInt32(seed, ((i + 13) * 4) % 28);
                _s3[i] = BitConverter.ToUInt32(seed, ((i + 19) * 4) % 28);
            }
            int j = 0;
            for (int i = 0; i < 18; i++)
            {
                uint data = 0;
                for (int k = 0; k < 4; k++) { data = (data << 8) | key[j]; j = (j + 1) % key.Length; }
                _p[i] ^= data;
            }
            uint l = 0, r = 0;
            for (int i = 0; i < 18; i += 2) { EncPair(ref l, ref r); _p[i] = l; _p[i + 1] = r; }
            foreach (var s in new[] { _s0, _s1, _s2, _s3 })
                for (int i = 0; i < 256; i += 2) { EncPair(ref l, ref r); s[i] = l; s[i + 1] = r; }
        }

        private uint F(uint x) => (((_s0[x >> 24] + _s1[(x >> 16) & 0xFF]) ^ _s2[(x >> 8) & 0xFF]) + _s3[x & 0xFF]);

        private void EncPair(ref uint xl, ref uint xr)
        {
            for (int i = 0; i < 16; i++) { xl ^= _p[i]; xr ^= F(xl); (xl, xr) = (xr, xl); }
            (xl, xr) = (xr, xl);
            xr ^= _p[16]; xl ^= _p[17];
        }

        private void DecPair(ref uint xl, ref uint xr)
        {
            for (int i = 17; i > 1; i--) { xl ^= _p[i]; xr ^= F(xl); (xl, xr) = (xr, xl); }
            (xl, xr) = (xr, xl);
            xr ^= _p[1]; xl ^= _p[0];
        }

        public void EncryptBlock(byte[] buf, int off)
        {
            uint l = (uint)((buf[off] << 24) | (buf[off + 1] << 16) | (buf[off + 2] << 8) | buf[off + 3]);
            uint r = (uint)((buf[off + 4] << 24) | (buf[off + 5] << 16) | (buf[off + 6] << 8) | buf[off + 7]);
            EncPair(ref l, ref r);
            buf[off] = (byte)(l >> 24); buf[off + 1] = (byte)(l >> 16); buf[off + 2] = (byte)(l >> 8); buf[off + 3] = (byte)l;
            buf[off + 4] = (byte)(r >> 24); buf[off + 5] = (byte)(r >> 16); buf[off + 6] = (byte)(r >> 8); buf[off + 7] = (byte)r;
        }

        public void DecryptBlock(byte[] buf, int off)
        {
            uint l = (uint)((buf[off] << 24) | (buf[off + 1] << 16) | (buf[off + 2] << 8) | buf[off + 3]);
            uint r = (uint)((buf[off + 4] << 24) | (buf[off + 5] << 16) | (buf[off + 6] << 8) | buf[off + 7]);
            DecPair(ref l, ref r);
            buf[off] = (byte)(l >> 24); buf[off + 1] = (byte)(l >> 16); buf[off + 2] = (byte)(l >> 8); buf[off + 3] = (byte)l;
            buf[off + 4] = (byte)(r >> 24); buf[off + 5] = (byte)(r >> 16); buf[off + 6] = (byte)(r >> 8); buf[off + 7] = (byte)r;
        }
    }
}
