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
    public sealed record Account(string Server, string LoginName, string AppPassword, string? DisplayName = null, string? Email = null)
    {
        /// <summary>Nama tampilan utama: fullname (DisplayName jika bukan username mentah), jika kosong email, fallback loginName.</summary>
        public string PreferredName =>
            !string.IsNullOrWhiteSpace(DisplayName) && !DisplayName!.Trim().Equals(LoginName, StringComparison.OrdinalIgnoreCase)
                ? DisplayName!.Trim()
                : !string.IsNullOrWhiteSpace(Email) ? Email!.Trim()
                : !string.IsNullOrWhiteSpace(DisplayName) ? DisplayName!.Trim()
                : LoginName;

        public string Display => $"{PreferredName} @ {new Uri(Server).Host}";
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

    /// <summary>Login Flow v2: buka browser, tunggu pengguna login (maks. 20 menit), simpan app password + profil fullname/email.</summary>
    public static async Task<Account> SignIn(string serverInput, CancellationToken ct)
    {
        var start = await GoshellCoreMethods.NextcloudLoginStart(serverInput);
        Ui.Open(start.LoginUrl);
        var deadline = DateTime.UtcNow.AddMinutes(20);
        while (DateTime.UtcNow < deadline)
        {
            await Task.Delay(2000, ct);
            if (await GoshellCoreMethods.NextcloudLoginPoll(start) is not { } a) continue;
            string? dn = null, email = null;
            try
            {
                var p = await GoshellCoreMethods.NextcloudUserProfile(a);
                if (!string.IsNullOrWhiteSpace(p.DisplayName)) dn = p.DisplayName.Trim();
                if (!string.IsNullOrWhiteSpace(p.Email)) email = p.Email.Trim();
            }
            catch { }
            var acc = new Account(a.Server, a.LoginName, a.AppPassword, dn, email);
            CredentialStore.Save(Target, JsonSerializer.SerializeToUtf8Bytes(acc));
            return acc;
        }
        throw new AuthCancelledException();
    }

    /// <summary>Segarkan profil fullname & email dari server Nextcloud untuk akun yang sudah login.</summary>
    public static async Task<Account?> RefreshProfileAsync()
    {
        if (Current is not { } cur) return null;
        try
        {
            var p = await GoshellCoreMethods.NextcloudUserProfile(cur.ToCore());
            var dn = string.IsNullOrWhiteSpace(p.DisplayName) ? null : p.DisplayName.Trim();
            var em = string.IsNullOrWhiteSpace(p.Email) ? null : p.Email.Trim();
            if (dn == cur.DisplayName && em == cur.Email) return cur;
            var updated = cur with { DisplayName = dn, Email = em };
            CredentialStore.Save(Target, JsonSerializer.SerializeToUtf8Bytes(updated));
            return updated;
        }
        catch { return cur; }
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
