using System;
using System.Collections.Generic;
using GoShell;

/// <summary>Uji pengaman: penyamaran log, peringatan port forwarding, deteksi perintah berisiko, dan UPDATE/DELETE satu baris.</summary>
internal static class SafetyTests
{
    private static void Eq(string? expected, string? actual, string what)
    {
        if (expected != actual) throw new Exception($"{what}: diharapkan «{expected}», didapat «{actual}»");
    }

    private static void True(bool v, string what)
    {
        if (!v) throw new Exception(what);
    }

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("log: token di query string & header disamarkan", () =>
        {
            Eq("GET https://api.x/v1?a=1&access_token=*** gagal", LogRedact.Apply("GET https://api.x/v1?a=1&access_token=abcDEF123 gagal"), "query");
            Eq("?api_key=***&b=2", LogRedact.Apply("?api_key=s3cr3t&b=2"), "api_key");
            Eq("Authorization: Bearer ***", LogRedact.Apply("Authorization: Bearer eyJhbGciOi.xyz"), "bearer");
            Eq("https://***:***@git.example.com/repo", LogRedact.Apply("https://budi:rahasia@git.example.com/repo"), "url");
            Eq("Timeout ke 10.0.0.1:22", LogRedact.Apply("Timeout ke 10.0.0.1:22"), "teks biasa tidak berubah");
        });

        yield return ("forward: loopback aman, 0.0.0.0/LAN diberi peringatan", () =>
        {
            True(ForwardCheck.IsLoopback("127.0.0.1"), "127.0.0.1");
            True(ForwardCheck.IsLoopback("localhost"), "localhost");
            True(ForwardCheck.IsLoopback("[::1]"), "::1");
            True(ForwardCheck.IsLoopback(""), "kosong = bawaan loopback");
            Eq(null, ForwardCheck.ExposureWarning("127.0.0.1", false), "loopback");
            True(ForwardCheck.ExposureWarning("0.0.0.0", false)!.Contains("semua komputer"), "0.0.0.0");
            True(ForwardCheck.ExposureWarning("192.168.1.5", false)!.Contains("192.168.1.5"), "LAN");
            True(ForwardCheck.ExposureWarning("0.0.0.0", true)!.Contains("GatewayPorts"), "remote");
        });

        yield return ("forward: port lokal yang sedang dipakai terdeteksi", () =>
        {
            var l = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
            l.Start();
            try
            {
                var port = ((System.Net.IPEndPoint)l.LocalEndpoint).Port;
                True(ForwardCheck.LocalPortBusy("127.0.0.1", port) != null, "port terpakai harus terdeteksi");
            }
            finally { l.Stop(); }
            Eq(null, ForwardCheck.LocalPortBusy("nama-host", 8080), "nama host tidak dicek");
        });

        yield return ("snippet: perintah berbahaya terdeteksi", () =>
        {
            foreach (var c in new[]
            {
                "rm -rf /", "sudo rm -rf /var/www/*", "rm -r ~", "mkfs.ext4 /dev/sdb1", "dd if=/dev/zero of=/dev/sda bs=1M",
                "sudo reboot", "systemctl stop nginx", "mysql -e 'DROP DATABASE app'", "TRUNCATE TABLE log",
                "iptables -F", "userdel budi", "kill -9 -1", ":(){ :|:& };:",
            })
                True(CommandSafety.DangerReason(c) != null, "harus terdeteksi: " + c);
        });

        yield return ("snippet: perintah biasa tidak ditandai", () =>
        {
            foreach (var c in new[]
            {
                "ls -la /", "rm old.log", "rm -f /tmp/a.txt", "df -h", "systemctl status nginx", "systemctl restart php-fpm",
                "tail -f /var/log/syslog", "SELECT * FROM users", "git pull && npm run build",
            })
                Eq(null, CommandSafety.DangerReason(c), "tidak boleh ditandai: " + c);
        });

        yield return ("sql: UPDATE/DELETE tanpa primary key dibatasi satu baris", () =>
        {
            Eq("UPDATE `t` SET a=1 WHERE b=2;", SqlText.UpdateOne("`t`", "a=1", "b=2", SqlDialect.MySql, true), "dengan pk");
            Eq("UPDATE `t` SET a=1 WHERE b=2 LIMIT 1;", SqlText.UpdateOne("`t`", "a=1", "b=2", SqlDialect.MySql, false), "mysql");
            Eq("UPDATE TOP (1) [t] SET a=1 WHERE b=2;", SqlText.UpdateOne("[t]", "a=1", "b=2", SqlDialect.SqlServer, false), "mssql");
            Eq("UPDATE \"t\" SET a=1 WHERE ctid = (SELECT ctid FROM \"t\" WHERE b=2 LIMIT 1);", SqlText.UpdateOne("\"t\"", "a=1", "b=2", SqlDialect.Postgres, false), "pg");
            Eq("DELETE FROM \"t\" WHERE rowid = (SELECT rowid FROM \"t\" WHERE b=2 LIMIT 1);", SqlText.DeleteOne("\"t\"", "b=2", SqlDialect.Sqlite, false), "sqlite");
            Eq("DELETE TOP (1) FROM [t] WHERE b=2;", SqlText.DeleteOne("[t]", "b=2", SqlDialect.SqlServer, false), "mssql delete");
            Eq("DELETE FROM `t` WHERE b=2;", SqlText.DeleteOne("`t`", "b=2", SqlDialect.MySql, true), "delete dengan pk");
        });
    }
}
