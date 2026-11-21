using System;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using uniffi.goshell_core;

namespace GoShell;

/// <summary>
/// Akun GoCloud/Nextcloud. Login (Login Flow v2), validasi alamat, pencabutan app password, dan seluruh transfer vault
/// (WebDAV + ETag) dikerjakan core (<c>core/src/sync.rs</c>); kelas ini hanya mengurus UI login di browser dan
/// menyimpan kredensial di Windows Credential Manager (DPAPI).
/// </summary>
internal static class Nextcloud
{
    private const string Target = "GoShell/nextcloud";

    /// <summary>Kredensial tersimpan (Credential Manager, DPAPI).</summary>
    public sealed record Account(string Server, string LoginName, string AppPassword)
    {
        public string Display => $"{LoginName} @ {new Uri(Server).Host}";
        public NextcloudAccount ToCore() => new(Server, LoginName, AppPassword);
    }

    public static Account? Current
    {
        get
        {
            var raw = CredentialStore.Read(Target);
            if (raw == null) return null;
            try { return JsonSerializer.Deserialize<Account>(raw); } catch { return null; }
        }
    }

    public static bool Connected => Current != null;

    /// <summary>Normalkan & validasi URL server (wajib https kecuali localhost untuk uji).</summary>
    public static string NormalizeServer(string input) => GoshellCoreMethods.NextcloudNormalizeServer(input);

    /// <summary>Login Flow v2: buka browser, tunggu pengguna login (maks. 20 menit), simpan app password.</summary>
    public static async Task<Account> SignIn(string serverInput, CancellationToken ct)
    {
        var start = await GoshellCoreMethods.NextcloudLoginStart(serverInput);
        Ui.Open(start.LoginUrl);
        var deadline = DateTime.UtcNow.AddMinutes(20);
        while (DateTime.UtcNow < deadline)
        {
            await Task.Delay(2000, ct);
            if (await GoshellCoreMethods.NextcloudLoginPoll(start) is not { } a) continue;
            var acc = new Account(a.Server, a.LoginName, a.AppPassword);
            CredentialStore.Save(Target, JsonSerializer.SerializeToUtf8Bytes(acc));
            return acc;
        }
        throw new AuthCancelledException();
    }

    /// <summary>Putuskan: cabut app password di server (best effort), lalu hapus dari PC ini.</summary>
    public static async Task SignOut()
    {
        if (Current is { } a)
        {
            try { await GoshellCoreMethods.NextcloudRevoke(a.ToCore()); } catch { }
        }
        Forget();
    }

    /// <summary>Lupakan kredensial lokal (mis. app password sudah dicabut di server).</summary>
    public static void Forget() => CredentialStore.Delete(Target);
}
