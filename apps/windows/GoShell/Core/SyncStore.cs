using System;
using System.Threading.Tasks;

namespace GoShell;

internal enum SyncProvider { Google, Nextcloud }

/// <summary>Penyimpanan salinan vault terenkripsi: Google Drive (appDataFolder) atau Nextcloud (WebDAV).</summary>
internal static class SyncStore
{
    private const string Key = "sync.provider";

    public static SyncProvider Provider => Settings.Str(Key) == "nextcloud" ? SyncProvider.Nextcloud : SyncProvider.Google;

    public static void Use(SyncProvider p) => Settings.Set(Key, p == SyncProvider.Nextcloud ? "nextcloud" : "google");

    public static string Name => Provider == SyncProvider.Nextcloud ? "Nextcloud" : "Google Drive";

    public static bool HasCredentials => Provider == SyncProvider.Nextcloud ? Nextcloud.Connected : GoogleTokens.HasRefreshToken;

    public static async Task<object?> Find() =>
        Provider == SyncProvider.Nextcloud ? await Nextcloud.Find() : await DriveClient.Find();

    public static Task<byte[]> Download(object remote) => remote switch
    {
        Nextcloud.RemoteFile n => Nextcloud.Download(n),
        DriveClient.RemoteFile d => DriveClient.Download(d),
        _ => throw new ArgumentException("salinan vault tidak dikenal"),
    };

    public static Task Upload(byte[] blob, object? remote) =>
        Provider == SyncProvider.Nextcloud ? Nextcloud.Upload(blob, remote as Nextcloud.RemoteFile) : DriveClient.Upload(blob, remote as DriveClient.RemoteFile);
}
