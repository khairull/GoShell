using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

internal enum SyncProvider { Nextcloud, Google }

/// <summary>
/// Penyedia salinan vault terenkripsi yang terhubung di PC ini: GoCloud/Nextcloud dan/atau Google Drive.
/// Gabung & unggah dikerjakan core (<c>Vault.sync</c>); kelas ini hanya menyimpan pilihan penyedia dan menyiapkan
/// kredensial (app password GoCloud/Nextcloud dari Credential Manager, access token Google yang masih berlaku).
/// </summary>
internal static class SyncStore
{
    private const string Key = "sync.providers";
    private const string LegacyKey = "sync.provider";

    /// <summary>Penyedia yang terhubung, urutan tetap: GoCloud/Nextcloud dulu, lalu Google.</summary>
    public static IReadOnlyList<SyncProvider> Providers
    {
        get
        {
            var raw = Settings.Str(Key);
            if (raw == null && Settings.Str(LegacyKey) is { } legacy)
            {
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

    public static string NameOf(SyncProvider p) => p == SyncProvider.Nextcloud ? "GoCloud/Nextcloud" : "Google Drive";

    /// <summary>Nama penyedia dari core (error <c>CloudAuth</c>, laporan sync) → enum.</summary>
    public static SyncProvider? FromName(string name) => name switch
    {
        "GoCloud" or "GoCloud/Nextcloud" or "Nextcloud" => SyncProvider.Nextcloud,
        "Google Drive" => SyncProvider.Google,
        _ => null,
    };

    /// <summary>Nama tampilan untuk nama penyedia dari core (mis. "GoCloud" → "GoCloud/Nextcloud").</summary>
    public static string Display(string coreName) => FromName(coreName) is { } p ? NameOf(p) : coreName;

    /// <summary>Nama semua penyedia aktif, mis. "GoCloud/Nextcloud + Google Drive".</summary>
    public static string Name => Providers.Count == 0 ? "cloud" : string.Join(" + ", Providers.Select(NameOf));

    public static bool HasCredentials(SyncProvider p) => p == SyncProvider.Nextcloud ? Nextcloud.Connected : GoogleTokens.HasRefreshToken;

    /// <summary>Label akun untuk tampilan (mis. "budi @ gocloud.gorontaloprov.go.id").</summary>
    public static string? Account(SyncProvider p) => p == SyncProvider.Nextcloud ? Nextcloud.Current?.Display : null;

    /// <summary>Penyedia dalam bentuk core, lengkap dengan kredensialnya.</summary>
    public static async Task<CloudProvider> ToCore(SyncProvider p) => p == SyncProvider.Nextcloud
        ? new CloudProvider.Nextcloud((Nextcloud.Current ?? throw new NotSignedInException()).ToCore())
        : new CloudProvider.GoogleDrive(await GoogleTokens.ValidAccessToken());

    public static async Task<CloudProvider[]> ToCore(IEnumerable<SyncProvider> ps)
    {
        var list = new List<CloudProvider>();
        foreach (var p in ps) list.Add(await ToCore(p));
        return [.. list];
    }

    /// <summary>Unduh salinan vault (terenkripsi) dari satu penyedia; null bila belum ada.</summary>
    public static async Task<byte[]?> Fetch(SyncProvider p) => await GoshellCoreMethods.CloudFetchVault(await ToCore(p));

    public static Task SignOut(SyncProvider p)
    {
        if (p == SyncProvider.Nextcloud) return Nextcloud.SignOut();
        GoogleTokens.Forget();
        return Task.CompletedTask;
    }
}
