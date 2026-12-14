using System;
using System.Collections.Generic;
using GoShell;

// Uji skenario pengaman auto-isi sudo. Keluar dengan kode 1 bila ada yang gagal.
var tests = new List<(string Name, Action Run)>();
void Test(string name, Action run) => tests.Add((name, run));
void Eq<T>(T expected, T actual, string what = "")
{
    if (!EqualityComparer<T>.Default.Equals(expected, actual))
        throw new Exception($"{what} diharapkan {expected}, didapat {actual}");
}

const string Home = "admin@web01:~$ ";
const string SudoPrompt = "\r\n[sudo] password for admin: ";

var clock = DateTime.UtcNow;
SudoGuard New()
{
    clock = DateTime.UtcNow;
    var g = new SudoGuard("admin", () => clock);
    // Enter pertama di prompt asli: GoShell mempelajari admin@web01
    g.OnOutput("Welcome\r\n" + Home);
    g.OnInput("ls\r", Home + "ls");
    g.OnOutput("ls\r\nfile.txt\r\n" + Home);
    return g;
}

Test("sudo biasa dari prompt asli → isi otomatis", () =>
{
    var g = New();
    Eq("web01", g.HomeHost);
    g.OnInput("sudo apt update\r", Home + "sudo apt update");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
    Eq(true, g.PromptStillWaiting(), "prompt masih menunggu");
});

Test("sudo dari riwayat (panah atas) → isi otomatis", () =>
{
    var g = New();
    g.OnInput("\x1b[A", Home);
    g.OnInput("\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
});

Test("kode panah tidak ikut jadi ketikan", () =>
{
    var g = New();
    g.OnInput("\x1b[A\x1b[B\x1bOH", Home);
    g.OnInput("\r", Home + "sudo systemctl restart nginx");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
});

Test("teks prompt dari file (didahului baris lain) → tidak diisi", () =>
{
    var g = New();
    g.OnInput("sudo cat catatan.txt\r", Home + "sudo cat catatan.txt");
    Eq(SudoVerdict.None, g.OnOutput("\r\nhalo\r\n[sudo] password for admin: "));
});

Test("teks prompt yang sudah diikuti baris baru → tidak diisi", () =>
{
    var g = New();
    g.OnInput("sudo cat catatan.txt\r", Home + "sudo cat catatan.txt");
    Eq(SudoVerdict.None, g.OnOutput("\r\n[sudo] password for admin:\r\n"));
    Eq(SudoVerdict.None, g.OnOutput(Home));
});

Test("prompt hilang sebelum password dikirim → PromptStillWaiting false", () =>
{
    var g = New();
    g.OnInput("sudo ls\r", Home + "sudo ls");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
    g.MarkFilled();
    g.OnOutput("\r\n" + Home);
    Eq(false, g.PromptStillWaiting());
});

Test("perintah tanpa sudo → tidak siaga", () =>
{
    var g = New();
    g.OnInput("cat catatan.txt\r", Home + "cat catatan.txt");
    Eq(SudoVerdict.None, g.OnOutput(SudoPrompt));
});

Test("kata sudo di output server tidak memicu", () =>
{
    var g = New();
    g.OnInput("echo halo\r", Home + "echo halo");
    Eq(SudoVerdict.None, g.OnOutput("\r\nrun sudo now\r\n[sudo] password for admin: "));
});

Test("setelah ssh ke server lain → minta konfirmasi walau prompt dipalsukan", () =>
{
    var g = New();
    g.OnInput("ssh admin@lain\r", Home + "ssh admin@lain");
    Eq(true, g.Nested);
    g.OnOutput("\r\n" + Home); // server lain memalsukan prompt admin@web01
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput(SudoPrompt));
    Eq(true, g.AwaitingConfirm);
});

Test("ssh dari riwayat juga terdeteksi", () =>
{
    var g = New();
    g.OnInput("\x1b[A", Home);
    g.OnInput("\r", Home + "ssh db02");
    Eq(true, g.Nested);
});

Test("prompt di server lain (bukan prompt asli) → konfirmasi", () =>
{
    var g = New();
    g.OnInput("sudo su\r", "admin@db02:~$ sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput(SudoPrompt));
});

Test("prompt sudo untuk user lain → tidak diisi", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.OtherUser, g.OnOutput("\r\n[sudo] password for bob: "));
    Eq("bob", g.PromptUser);
});

Test("Password: polos → konfirmasi", () =>
{
    var g = New();
    g.OnInput("sudo ssh-keygen\r", Home + "sudo ssh-keygen");
    Eq(SudoVerdict.Confirm, g.OnOutput("\r\nPassword: "));
});

Test("prompt shell tidak dikenal → konfirmasi", () =>
{
    var g = new SudoGuard("admin", () => clock);
    g.OnOutput("$ ");
    g.OnInput("sudo su\r", "$ sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput(SudoPrompt));
    Eq(null, g.HomeHost);
});

Test("password salah → berhenti, tidak mengisi ulang", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
    g.MarkFilled();
    clock += TimeSpan.FromSeconds(5);
    Eq(SudoVerdict.None, g.OnOutput("\r\nSorry, try again.\r\n[sudo] password for admin: "));
});

Test("konfirmasi kedaluwarsa setelah batas waktu", () =>
{
    var g = New();
    g.OnInput("sudo su\r", "admin@db02:~$ sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput(SudoPrompt));
    clock += SudoGuard.ConfirmTimeout + TimeSpan.FromSeconds(1);
    Eq(false, g.AwaitingConfirm);
});

Test("mengetik sendiri saat menunggu konfirmasi → konfirmasi batal", () =>
{
    var g = New();
    g.OnInput("sudo su\r", "admin@db02:~$ sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput(SudoPrompt));
    g.OnInput("rahasia\r");
    Eq(false, g.AwaitingConfirm);
});

Test("Ctrl+C membatalkan siaga", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    g.OnInput("\u0003");
    Eq(SudoVerdict.None, g.OnOutput(SudoPrompt));
});

Test("panel broadcast (tanpa baris xterm): baris layar dari gema", () =>
{
    var g = new SudoGuard("admin", () => clock);
    g.OnOutput("Welcome\r\n" + Home);
    g.OnInput("ls\r");
    Eq("web01", g.HomeHost);
    g.OnOutput("ls\r\nfile.txt\r\n" + Home);
    g.OnInput("sudo su");
    g.OnOutput("sudo su");
    g.OnInput("\r");
    Eq(SudoVerdict.Fill, g.OnOutput(SudoPrompt));
});

Test("gema perintah datang terlambat → tetap diisi", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo s");
    Eq(SudoVerdict.Fill, g.OnOutput("u" + SudoPrompt));
});

Test("sudo-rs (Ubuntu 26.04): \"[sudo: authenticate] Password:\" → isi otomatis", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput("\r\n[sudo: authenticate] Password: "));
    Eq(true, g.PromptStillWaiting(), "prompt masih menunggu");
});

Test("sudo-rs dengan nama user lain → tidak diisi", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.OtherUser, g.OnOutput("\r\n[sudo: authenticate] Password for bob: "));
});

Test("sudo-rs dari prompt asing → tanya dulu", () =>
{
    var g = New();
    g.OnInput("sudo su\r", "admin@db02:~$ sudo su");
    Eq(SudoVerdict.Confirm, g.OnOutput("\r\n[sudo: authenticate] Password: "));
});

Test("sudo-rs password salah → berhenti, tidak mengisi ulang", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput("\r\n[sudo: authenticate] Password: "));
    g.MarkFilled();
    clock += TimeSpan.FromSeconds(5);
    Eq(SudoVerdict.None, g.OnOutput("********\r\nsudo: Authentication failed, try again.\r\n[sudo: authenticate] Password: "));
});

Test("prompt sudo bahasa Indonesia", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput("\r\n[sudo] kata sandi untuk admin: "));
});

Test("prompt dengan warna ANSI", () =>
{
    var g = New();
    g.OnInput("sudo su\r", Home + "sudo su");
    Eq(SudoVerdict.Fill, g.OnOutput("\r\n\x1b[1m[sudo] password for admin:\x1b[0m "));
});

foreach (var t in SchemaTests.All()) tests.Add(t);
foreach (var t in CopyTests.All()) tests.Add(t);
foreach (var t in SqlTextTests.All()) tests.Add(t);
foreach (var t in SafetyTests.All()) tests.Add(t);
foreach (var t in ApiStoreTests.All()) tests.Add(t);
foreach (var t in ApiFeatureTests.All()) tests.Add(t);
foreach (var t in ApiImportRunnerTests.All()) tests.Add(t);
foreach (var t in AgentPolicyTests.All()) tests.Add(t); // AGEN-AI
foreach (var t in StoreUpdateTests.All()) tests.Add(t);
foreach (var t in ShotFileTests.All()) tests.Add(t);
foreach (var t in ReportBuilderTests.All()) tests.Add(t);
foreach (var t in ImageEditTests.All()) tests.Add(t);

int failed = 0;
foreach (var (name, run) in tests)
{
    try { run(); Console.WriteLine($"  ok    {name}"); }
    catch (Exception e) { failed++; Console.WriteLine($"  GAGAL {name}: {e.Message}"); }
}
Console.WriteLine($"{tests.Count - failed}/{tests.Count} lolos");
return failed == 0 ? 0 : 1;
