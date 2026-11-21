using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;

namespace GoShell;

internal enum SyncProvider { Nextcloud, Google }

/// <summary>
/// Penyimpanan salinan vault terenkripsi. Bisa lebih dari satu sekaligus: GoCloud (Nextcloud, WebDAV) dan/atau
/// Google Drive (appDataFolder). Setiap sync menggabungkan salinan dari semua penyedia, lalu mengunggah hasil
/// gabungan ke penyedia yang tertinggal — sehingga semuanya berisi vault yang sama.
/// </summary>
internal static class SyncStore
{
    private const string Key = "sync.providers";
    private const string LegacyKey = "sync.provider";

    /// <summary>Penyedia yang terhubung, urutan tetap: GoCloud dulu, lalu Google.</summary>
    public static IReadOnlyList<SyncProvider> Providers
    {
        get
        {
            var raw = Settings.Str(Key);
            if (raw == null && Settings.Str(LegacyKey) is { } legacy)
            {
                // Versi sebelumnya hanya menyimpan satu penyedia
                raw = legacy;
                Settings.Set(Key, raw);
                Settings.Set(LegacyKey, null);
            }
            var set = (raw ?? "").Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
            var list = new List<SyncProvider>();
            if (set.Contains("nextcloud")) list.Add(SyncProvider.Nextcloud);
            if (set.Contains("google")) list.Add(SyncProvider.Google);
            return list;
        }
    }

    private static void Save(IEnumerable<SyncProvider> ps) =>
        Settings.Set(Key, ps.Any() ? string.Join(",", ps.Distinct().Select(p => p == SyncProvider.Nextcloud ? "nextcloud" : "google")) : null);

    public static void Add(SyncProvider p) => Save(Providers.Append(p));
    public static void Remove(SyncProvider p) => Save(Providers.Where(x => x != p));
    public static bool Has(SyncProvider p) => Providers.Contains(p);

    public static string NameOf(SyncProvider p) => p == SyncProvider.Nextcloud ? "GoCloud" : "Google Drive";

    /// <summary>Nama semua penyedia aktif, mis. "GoCloud + Google Drive".</summary>
    public static string Name => Providers.Count == 0 ? "cloud" : string.Join(" + ", Providers.Select(NameOf));

    public static bool HasCredentials(SyncProvider p) => p == SyncProvider.Nextcloud ? Nextcloud.Connected : GoogleTokens.HasRefreshToken;

    /// <summary>Label akun untuk tampilan (mis. "budi @ gocloud.gorontaloprov.go.id").</summary>
    public static string? Account(SyncProvider p) => p == SyncProvider.Nextcloud ? Nextcloud.Current?.Display : null;

    public static async Task<object?> Find(SyncProvider p) =>
        p == SyncProvider.Nextcloud ? await Nextcloud.Find() : await DriveClient.Find();

    public static Task<byte[]> Download(object remote) => remote switch
    {
        Nextcloud.RemoteFile n => Nextcloud.Download(n),
        DriveClient.RemoteFile d => DriveClient.Download(d),
        _ => throw new ArgumentException("salinan vault tidak dikenal"),
    };

    public static Task Upload(SyncProvider p, byte[] blob, object? remote) =>
        p == SyncProvider.Nextcloud ? Nextcloud.Upload(blob, remote as Nextcloud.RemoteFile) : DriveClient.Upload(blob, remote as DriveClient.RemoteFile);

    public static Task SignOut(SyncProvider p)
    {
        if (p == SyncProvider.Nextcloud) return Nextcloud.SignOut();
        GoogleTokens.Forget();
        return Task.CompletedTask;
    }
}
