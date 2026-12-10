using System;
using System.Collections.Generic;
using GoShell;

/// <summary>Uji logika murni pembaruan in-app versi Microsoft Store (Core/StoreUpdateLogic.cs).</summary>
internal static class StoreUpdateTests
{
    private static void True(bool cond, string what)
    {
        if (!cond) throw new Exception(what);
    }

    private static readonly DateTimeOffset T0 = new(2026, 12, 10, 9, 0, 0, TimeSpan.FromHours(8));

    public static IEnumerable<(string Name, Action Run)> All()
    {
        yield return ("store-update: jadwal cek 6 jam, ulang 1 jam bila gagal", () =>
        {
            True(StoreUpdateLogic.DueForCheck(null, null, T0), "belum pernah dicek → cek");
            True(!StoreUpdateLogic.DueForCheck(T0, T0, T0.AddHours(5.9)), "berhasil 5,9 jam lalu → belum");
            True(StoreUpdateLogic.DueForCheck(T0, T0, T0.AddHours(6)), "berhasil 6 jam lalu → cek");
            True(!StoreUpdateLogic.DueForCheck(T0, null, T0.AddMinutes(59)), "gagal 59 menit lalu → belum");
            True(StoreUpdateLogic.DueForCheck(T0, null, T0.AddHours(1)), "gagal 1 jam lalu → coba lagi");
            True(!StoreUpdateLogic.DueForCheck(T0.AddHours(3), T0, T0.AddHours(3.5)), "percobaan terakhir (gagal) lebih baru dari keberhasilan → jeda 1 jam");
            True(StoreUpdateLogic.DueForCheck(T0, T0, T0.AddHours(-1)), "jam mundur → cek");
        });

        yield return ("store-update: ringkasan paket — versi tertinggi, wajib bila ada yang wajib", () =>
        {
            True(StoreUpdateLogic.Summarize(Array.Empty<(string, bool)>()) == null, "kosong → null");
            var s = StoreUpdateLogic.Summarize(new[] { ("0.9.1", false), ("0.10.0", true), ("0.9.12", false) })!;
            True(s.Version == "0.10.0", $"versi tertinggi numerik, bukan teks (dapat {s.Version})");
            True(s.Mandatory && s.Packages == 3, "wajib & jumlah paket");
            True(!StoreUpdateLogic.Summarize(new[] { ("1.0.0", false) })!.Mandatory, "tidak wajib");
            True(StoreUpdateLogic.VersionText(1, 2, 3, 0) == "1.2.3" && StoreUpdateLogic.VersionText(1, 2, 3, 4) == "1.2.3.4", "teks versi");
        });

        yield return ("store-update: banner — Nanti permanen untuk biasa, sementara untuk wajib", () =>
        {
            var normal = new StoreUpdateInfo("1.0.1", false, 1);
            var mandatory = normal with { Mandatory = true };
            True(StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, normal, null, null, T0), "tersedia → tampil");
            True(!StoreUpdateLogic.BannerVisible(StoreUpdateStage.UpToDate, null, null, null, T0), "tanpa pembaruan → tidak");

            var (snooze, dismiss) = StoreUpdateLogic.Later(normal, T0);
            True(snooze == null && dismiss == "1.0.1", "biasa: simpan versi yang ditolak");
            True(!StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, normal, dismiss, null, T0.AddDays(30)), "versi ditolak tetap tersembunyi");
            True(StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, normal with { Version = "1.0.2" }, dismiss, null, T0), "versi lebih baru tampil lagi");

            (snooze, dismiss) = StoreUpdateLogic.Later(mandatory, T0);
            True(dismiss == null && snooze == T0 + StoreUpdateLogic.MandatorySnooze, "wajib: hanya ditunda");
            True(!StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, mandatory, null, snooze, T0.AddMinutes(10)), "wajib tersembunyi selama tunda");
            True(StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, mandatory, null, snooze, T0.AddMinutes(31)), "wajib muncul lagi setelah tunda");
            True(StoreUpdateLogic.BannerVisible(StoreUpdateStage.Available, mandatory, "1.0.1", null, T0), "wajib mengabaikan versi yang pernah ditolak");
            True(StoreUpdateLogic.BannerVisible(StoreUpdateStage.Downloading, normal, "1.0.1", T0.AddHours(1), T0), "sedang mengunduh selalu tampil");
            True(StoreUpdateLogic.LaterLabel(mandatory) != StoreUpdateLogic.LaterLabel(normal), "label tombol beda untuk wajib");
        });

        yield return ("store-update: teks banner & status", () =>
        {
            var normal = new StoreUpdateInfo("1.0.1", false, 1);
            var mandatory = normal with { Mandatory = true };
            True(StoreUpdateLogic.BannerTitle(normal) == "GoShell 1.0.1 tersedia", StoreUpdateLogic.BannerTitle(normal));
            True(StoreUpdateLogic.BannerTitle(mandatory).StartsWith("Pembaruan wajib") && StoreUpdateLogic.BannerTitle(mandatory).Contains("1.0.1"), "judul wajib");
            True(StoreUpdateLogic.BannerDetail(normal, StoreUpdateStage.Downloading, 0.426, null).Contains("43%"), "persen unduh dibulatkan");
            True(StoreUpdateLogic.BannerDetail(normal, StoreUpdateStage.Failed, 0, "X gagal") == "X gagal", "pesan gagal diteruskan");
            True(StoreUpdateLogic.StatusText(StoreUpdateStage.UpToDate, null, T0, T0.AddHours(2), 0, null) == "GoShell sudah versi terbaru · diperiksa 2 jam lalu", "status terbaru");
            True(StoreUpdateLogic.StatusText(StoreUpdateStage.Available, normal, T0, T0, 0, StoreUpdateLogic.CheckFailedMessage).Contains(StoreUpdateLogic.CheckFailedMessage), "cek manual gagal tetap terlihat");
            True(StoreUpdateLogic.Ago(T0, T0.AddSeconds(20)) == "baru saja" && StoreUpdateLogic.Ago(T0, T0.AddMinutes(5)) == "5 menit lalu"
                 && StoreUpdateLogic.Ago(T0, T0.AddDays(3)) == "3 hari lalu", "waktu relatif");
        });

        yield return ("store-update: progres Store 0–0,8 unduh, 0,8–1 pasang", () =>
        {
            var (st, f) = StoreUpdateLogic.MapProgress(0.4, false);
            True(st == StoreUpdateStage.Downloading && Math.Abs(f - 0.5) < 1e-9, "0,4 → unduh 50%");
            (st, f) = StoreUpdateLogic.MapProgress(0.9, false);
            True(st == StoreUpdateStage.Installing && Math.Abs(f - 0.5) < 1e-9, "0,9 → pasang 50%");
            (st, f) = StoreUpdateLogic.MapProgress(0.5, true);
            True(st == StoreUpdateStage.Installing && f == 0, "status Deploying → pasang walau total < 0,8");
            (st, f) = StoreUpdateLogic.MapProgress(double.NaN, false);
            True(st == StoreUpdateStage.Downloading && f == 0, "NaN aman");
            (_, f) = StoreUpdateLogic.MapProgress(1.7, false);
            True(f == 1, "dibatasi 1");
            True(StoreUpdateLogic.Percent(-1) == 0 && StoreUpdateLogic.Percent(2) == 100, "persen dibatasi");
        });

        yield return ("store-update: pesan hasil pemasangan", () =>
        {
            True(StoreUpdateLogic.ResultMessage("Completed") == null, "selesai → tanpa pesan");
            True(StoreUpdateLogic.ResultMessage("ErrorWiFiRequired")!.Contains("Wi-Fi"), "Wi-Fi");
            True(StoreUpdateLogic.ResultMessage("ErrorLowBattery")!.Contains("Baterai"), "baterai");
            True(StoreUpdateLogic.ResultMessage("OtherError") == StoreUpdateLogic.InstallFailedMessage, "lainnya → pesan umum");
        });

        yield return ("store-update: konfirmasi sesi aktif sebelum memasang", () =>
        {
            True(StoreUpdateLogic.ActiveWorkMessage(default) == null, "tanpa pekerjaan aktif → tanpa konfirmasi");
            var msg = StoreUpdateLogic.ActiveWorkMessage(new ActiveWork(Ssh: 2, Local: 0, Sftp: 1, Transfers: 0, Tunnels: 3, Agents: 1, Databases: 0))!;
            True(msg.Contains("• 2 sesi SSH") && msg.Contains("• 1 koneksi SFTP") && msg.Contains("• 3 port forwarding") && msg.Contains("• 1 agen AI"), msg);
            True(!msg.Contains("terminal lokal") && !msg.Contains("database"), "yang nol tidak ditulis");
            True(new ActiveWork(0, 1, 0, 0, 0, 0, 0).Any && !default(ActiveWork).Any, "Any");
        });
    }
}
