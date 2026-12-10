using System;
using System.Collections.Generic;
using System.Linq;

namespace GoShell;

// Logika murni pembaruan in-app versi Microsoft Store (tanpa WinUI / Windows.Services.Store) agar bisa diuji di
// GoShell.Tests. Pemanggilan StoreContext ada di Core/StoreUpdate.cs.

/// <summary>Tahap pembaruan Store yang ditampilkan di banner shell & halaman Tentang.</summary>
internal enum StoreUpdateStage { Idle, Checking, UpToDate, Available, Downloading, Installing, Installed, Failed }

/// <summary>Ringkasan pembaruan yang tersedia: versi tertinggi, wajib bila salah satu paket wajib.</summary>
internal sealed record StoreUpdateInfo(string Version, bool Mandatory, int Packages);

/// <summary>Pekerjaan yang akan terputus bila GoShell ditutup untuk memasang pembaruan.</summary>
internal readonly record struct ActiveWork(int Ssh, int Local, int Sftp, int Transfers, int Tunnels, int Agents, int Databases)
{
    public bool Any => Ssh + Local + Sftp + Transfers + Tunnels + Agents + Databases > 0;
}

internal static class StoreUpdateLogic
{
    /// <summary>Jeda setelah shell tampil sebelum cek pertama (agar tidak memperlambat pembukaan vault).</summary>
    public static readonly TimeSpan StartupDelay = TimeSpan.FromSeconds(8);
    /// <summary>Cek ulang berkala setelah cek yang berhasil.</summary>
    public static readonly TimeSpan CheckInterval = TimeSpan.FromHours(6);
    /// <summary>Cek otomatis yang gagal (mis. offline) dicoba lagi setelah selang ini.</summary>
    public static readonly TimeSpan RetryAfterFailure = TimeSpan.FromHours(1);
    /// <summary>Selang timer pemeriksa jadwal (tahan terhadap PC tidur: yang dihitung jam dinding).</summary>
    public static readonly TimeSpan TimerTick = TimeSpan.FromMinutes(15);
    /// <summary>Pembaruan wajib hanya boleh disembunyikan sementara.</summary>
    public static readonly TimeSpan MandatorySnooze = TimeSpan.FromMinutes(30);
    /// <summary>Batas waktu pasang diam-diam saat jendela ditutup (jendela sudah disembunyikan).</summary>
    public static readonly TimeSpan InstallOnCloseLimit = TimeSpan.FromMinutes(2);
    /// <summary>Microsoft Store melaporkan progres 0–0,8 untuk unduhan dan 0,8–1 untuk pemasangan.</summary>
    public const double DownloadShare = 0.8;

    public const string CheckFailedMessage = "Tidak dapat menghubungi Microsoft Store. Periksa koneksi internet lalu coba lagi.";
    public const string InstallFailedMessage = "Microsoft Store gagal memasang pembaruan. Coba lagi nanti, atau perbarui lewat aplikasi Microsoft Store.";

    /// <summary>
    /// Perlu cek otomatis sekarang? Belum pernah dicoba → ya. Percobaan terakhir berhasil → setelah
    /// <see cref="CheckInterval"/>. Percobaan terakhir gagal → setelah <see cref="RetryAfterFailure"/>.
    /// Jam mundur (zona waktu/jam diubah) dianggap perlu cek.
    /// </summary>
    public static bool DueForCheck(DateTimeOffset? lastAttempt, DateTimeOffset? lastSuccess, DateTimeOffset now)
    {
        if (lastAttempt is not { } attempt) return true;
        if (now < attempt) return true;
        var succeeded = lastSuccess is { } ok && ok >= attempt;
        return now - attempt >= (succeeded ? CheckInterval : RetryAfterFailure);
    }

    /// <summary>Versi paket untuk ditampilkan: revisi 0 (selalu 0 di Store) tidak ditulis.</summary>
    public static string VersionText(int major, int minor, int build, int revision) =>
        revision == 0 ? $"{major}.{minor}.{build}" : $"{major}.{minor}.{build}.{revision}";

    /// <summary>Gabungkan daftar paket pembaruan: versi tertinggi, wajib bila ada satu saja yang wajib. Kosong → null.</summary>
    public static StoreUpdateInfo? Summarize(IEnumerable<(string Version, bool Mandatory)> updates)
    {
        var list = updates.ToList();
        if (list.Count == 0) return null;
        static Version Parse(string v) => System.Version.TryParse(v, out var p) ? p : new Version(0, 0);
        var best = list.OrderByDescending(u => Parse(u.Version)).First().Version;
        return new StoreUpdateInfo(best, list.Any(u => u.Mandatory), list.Count);
    }

    /// <summary>
    /// Banner tampil? Selama mengunduh/memasang/gagal pasang selalu tampil. Pembaruan biasa: disembunyikan permanen
    /// untuk versi yang dipilih "Nanti". Pembaruan wajib: hanya tersembunyi sampai masa tunda habis.
    /// </summary>
    public static bool BannerVisible(StoreUpdateStage stage, StoreUpdateInfo? info, string? dismissedVersion, DateTimeOffset? snoozedUntil, DateTimeOffset now)
    {
        if (info == null) return false;
        if (stage is StoreUpdateStage.Downloading or StoreUpdateStage.Installing or StoreUpdateStage.Installed) return true;
        if (stage is not (StoreUpdateStage.Available or StoreUpdateStage.Failed or StoreUpdateStage.Checking)) return false;
        if (snoozedUntil is { } until && now < until) return false;
        return info.Mandatory || dismissedVersion != info.Version;
    }

    /// <summary>Akibat tombol "Nanti": pembaruan wajib ditunda sementara, pembaruan biasa disembunyikan untuk versi ini.</summary>
    public static (DateTimeOffset? SnoozeUntil, string? DismissVersion) Later(StoreUpdateInfo info, DateTimeOffset now) =>
        info.Mandatory ? (now + MandatorySnooze, null) : (null, info.Version);

    public static string LaterLabel(StoreUpdateInfo info) => info.Mandatory ? "Sembunyikan sementara" : "Nanti";

    public static string BannerTitle(StoreUpdateInfo info) =>
        info.Mandatory ? $"Pembaruan wajib — GoShell {info.Version} tersedia" : $"GoShell {info.Version} tersedia";

    public static string BannerDetail(StoreUpdateInfo info, StoreUpdateStage stage, double progress, string? error) => stage switch
    {
        StoreUpdateStage.Downloading => $"Mengunduh pembaruan… {Percent(progress)}%",
        StoreUpdateStage.Installing => $"Memasang pembaruan… {Percent(progress)}% — GoShell akan ditutup lalu dibuka lagi",
        StoreUpdateStage.Installed => "Pembaruan terpasang. Bila GoShell belum dibuka ulang otomatis, tutup lalu buka lagi.",
        StoreUpdateStage.Failed => error ?? InstallFailedMessage,
        _ => info.Mandatory
            ? "Versi ini wajib dipasang. Lewat Microsoft Store; GoShell ditutup sebentar lalu dibuka lagi."
            : "Pasang lewat Microsoft Store. GoShell ditutup sebentar lalu dibuka lagi.",
    };

    public static int Percent(double fraction) => (int)Math.Round(Math.Clamp(double.IsNaN(fraction) ? 0 : fraction, 0, 1) * 100);

    /// <summary>Progres total Store (0–1) → tahap & fraksi tahap itu (unduh 0–0,8, pasang 0,8–1).</summary>
    public static (StoreUpdateStage Stage, double Fraction) MapProgress(double total, bool deploying)
    {
        var t = Math.Clamp(double.IsNaN(total) ? 0 : total, 0, 1);
        if (deploying || t >= DownloadShare) return (StoreUpdateStage.Installing, Math.Clamp((t - DownloadShare) / (1 - DownloadShare), 0, 1));
        return (StoreUpdateStage.Downloading, t / DownloadShare);
    }

    /// <summary>Pesan untuk <c>StorePackageUpdateState</c> hasil akhir (nama enum). Completed → null.</summary>
    public static string? ResultMessage(string overallState) => overallState switch
    {
        "Completed" => null,
        "Canceled" => "Pembaruan dibatalkan.",
        "ErrorLowBattery" => "Baterai lemah — sambungkan pengisi daya lalu coba lagi.",
        "ErrorWiFiRecommended" or "ErrorWiFiRequired" => "Microsoft Store meminta koneksi Wi-Fi untuk mengunduh pembaruan ini.",
        _ => InstallFailedMessage,
    };

    /// <summary>Teks status untuk halaman/dialog Tentang.</summary>
    public static string StatusText(StoreUpdateStage stage, StoreUpdateInfo? info, DateTimeOffset? lastCheck, DateTimeOffset now, double progress, string? error)
    {
        var checkedText = lastCheck is { } lc ? $" · diperiksa {Ago(lc, now)}" : "";
        return stage switch
        {
            StoreUpdateStage.Checking => "Memeriksa pembaruan di Microsoft Store…",
            StoreUpdateStage.Downloading or StoreUpdateStage.Installing or StoreUpdateStage.Installed when info != null => BannerDetail(info, stage, progress, error),
            StoreUpdateStage.Available when info != null => (info.Mandatory ? $"Pembaruan wajib: GoShell {info.Version} tersedia" : $"GoShell {info.Version} tersedia")
                                                            + (error != null ? " · " + error : checkedText),
            StoreUpdateStage.Failed => error ?? InstallFailedMessage,
            StoreUpdateStage.UpToDate => "GoShell sudah versi terbaru" + checkedText,
            _ => "Pembaruan lewat Microsoft Store · belum diperiksa",
        };
    }

    public static string Ago(DateTimeOffset then, DateTimeOffset now)
    {
        var d = now - then;
        if (d < TimeSpan.FromMinutes(1)) return "baru saja";
        if (d < TimeSpan.FromHours(1)) return $"{(int)d.TotalMinutes} menit lalu";
        if (d < TimeSpan.FromDays(1)) return $"{(int)d.TotalHours} jam lalu";
        return $"{(int)d.TotalDays} hari lalu";
    }

    /// <summary>Isi konfirmasi sebelum memasang bila masih ada pekerjaan aktif; null bila tidak ada.</summary>
    public static string? ActiveWorkMessage(ActiveWork w)
    {
        if (!w.Any) return null;
        var items = new List<string>();
        void Add(int n, string what) { if (n > 0) items.Add($"• {n} {what}"); }
        Add(w.Ssh, "sesi SSH");
        Add(w.Local, "terminal lokal");
        Add(w.Sftp, "koneksi SFTP");
        Add(w.Transfers, "transfer file yang sedang berjalan");
        Add(w.Tunnels, "port forwarding (tunnel)");
        Add(w.Agents, "agen AI");
        Add(w.Databases, "koneksi database");
        return "GoShell akan ditutup untuk memasang pembaruan, dan yang berikut akan terputus:\n"
               + string.Join("\n", items)
               + "\n\nGoShell dibuka lagi otomatis setelah pembaruan selesai; vault perlu dibuka ulang.";
    }
}
