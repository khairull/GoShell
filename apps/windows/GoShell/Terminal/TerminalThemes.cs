using System.Linq;

namespace GoShell;

/// <summary>Tema terminal — sama persis dengan TerminalThemes.swift.</summary>
internal static class TerminalThemes
{
    /// <param name="Glow">Efek pendar fosfor ala monitor CRT (tema Hacker).</param>
    public sealed record Def(string Id, string Name, string Bg, string Fg, string Accent, string[] Ansi, bool Glow = false)
    {
        public bool IsLight => Id is "paper" or "sand";
    }

    public static readonly Def[] All =
    [
        new("goshell", "GoShell Night", "#0B0E13", "#E6EDF3", "#3FD0B4",
            ["#1B212A", "#F0616D", "#8BD450", "#F2C55A", "#5B9CF5", "#B48CF2", "#3FD0B4", "#C9D1D9",
             "#4B5563", "#FF7B86", "#A6E36E", "#FFD77A", "#7DB3FF", "#CBA6FF", "#6EE7CF", "#FFFFFF"]),
        new("ocean", "Deep Ocean", "#0A1628", "#D6E4F5", "#5B9CF5",
            ["#14243B", "#F07178", "#9ADE7B", "#FFCB6B", "#5B9CF5", "#C792EA", "#4FD6E8", "#C3D3E8",
             "#3B4E6B", "#FF8B92", "#B5F09A", "#FFDB8E", "#82B6FF", "#DDB3FF", "#7DE8F5", "#FFFFFF"]),
        new("violet", "Violet Dusk", "#14101F", "#E9E2F7", "#9D7CF2",
            ["#221B33", "#FF6B8B", "#7EE0A2", "#F5D07A", "#7A9CFF", "#C49BFF", "#6FD9E0", "#D9D0EC",
             "#4A4063", "#FF8FA8", "#9FF0BC", "#FFE19C", "#9DB6FF", "#DCBDFF", "#93EBF0", "#FFFFFF"]),
        new("forest", "Forest Mist", "#0E1612", "#DCEADF", "#7FD18B",
            ["#1A2620", "#E5786D", "#7FD18B", "#E3C76A", "#6FA8DC", "#C59AD9", "#6CCFBF", "#C8D8CC",
             "#3E5247", "#F2958B", "#A0E3A9", "#F0DA8E", "#93C1E8", "#D8B6E6", "#8FE0D3", "#FFFFFF"]),
        new("ember", "Ember", "#17110E", "#F2E6DC", "#F2A65A",
            ["#271D18", "#F0616D", "#B6D46B", "#F2A65A", "#7BA7E0", "#D88AC0", "#68C6B8", "#E0D2C5",
             "#544036", "#FF8590", "#CBE68C", "#FFC07E", "#9CC0F0", "#EBA6D4", "#8ADBCE", "#FFFFFF"]),
        // Kontras tinggi: warna menyala di atas latar sangat gelap — jelas di ruang terang / proyektor
        new("neon", "Neon", "#07080C", "#F5F7FA", "#00E5FF",
            ["#1A1D26", "#FF3B5C", "#3DFF7A", "#FFE14D", "#3D9BFF", "#E04DFF", "#00E5FF", "#E6E9EF",
             "#5A6070", "#FF6B85", "#7CFFA6", "#FFF07A", "#6FB8FF", "#EE80FF", "#66F0FF", "#FFFFFF"]),
        new("contrast", "Kontras Tinggi", "#000000", "#FFFFFF", "#FFD60A",
            ["#000000", "#FF4040", "#3CFF3C", "#FFEB3B", "#4D9DFF", "#FF5CFF", "#3CFFFF", "#E0E0E0",
             "#808080", "#FF7070", "#80FF80", "#FFF380", "#80BBFF", "#FF99FF", "#99FFFF", "#FFFFFF"]),
        // Hacker: fosfor hijau di atas hitam, merah & kuning tetap dipertahankan agar error/peringatan tetap terbaca
        new("hacker", "Hacker", "#020A04", "#39FF6A", "#39FF6A",
            ["#0B1A0F", "#FF4D4D", "#39FF6A", "#C8FF4D", "#2BD9A0", "#7CFFB2", "#4DFFD2", "#A6F5BC",
             "#2E5C3A", "#FF7A7A", "#8CFFAB", "#E2FF8C", "#5CF0C0", "#B0FFD2", "#8CFFE6", "#E8FFEE"], Glow: true),
        new("paper", "Paper Light", "#F7F6F2", "#24262B", "#0F9D84",
            ["#24262B", "#C8323F", "#3C8A2E", "#A86E00", "#2462C4", "#8A3FC0", "#0F8C80", "#C7C4BC",
             "#6B6E75", "#E04452", "#4FA63F", "#C48612", "#3A7BE0", "#A257D9", "#18A898", "#F7F6F2"]),
        new("sand", "Sand", "#F3EDE2", "#3A3226", "#C46F2E",
            ["#3A3226", "#B83A3A", "#5E8A2E", "#B07A12", "#3567A8", "#8E4C9E", "#2F8A86", "#CFC6B6",
             "#7A6F5E", "#D14F4F", "#73A33C", "#CC921F", "#4A80C4", "#A865B8", "#3BA39E", "#F3EDE2"]),
    ];

    /// <summary>Tanpa pilihan tema: ikut mode app (gelap → GoShell Night, terang → Paper Light).</summary>
    /// <summary>Tema host → tema bawaan di pengaturan Terminal → ikut mode app (gelap: GoShell Night, terang: Paper Light).</summary>
    public static Def Get(string? id) =>
        All.FirstOrDefault(t => t.Id == id)
        ?? All.FirstOrDefault(t => t.Id == TerminalLook.DefaultTheme)
        ?? (App.Model.IsDark ? All[0] : All.First(t => t.Id == "paper"));

    /// <summary>Objek tema untuk xterm.js.</summary>
    public static object ToXterm(Def d)
    {
        string[] names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
        var t = new System.Collections.Generic.Dictionary<string, string>
        {
            ["background"] = d.Bg, ["foreground"] = d.Fg, ["cursor"] = d.Accent, ["cursorAccent"] = d.Bg,
            ["selectionBackground"] = d.Accent + "59",
        };
        for (int i = 0; i < 8; i++)
        {
            t[names[i]] = d.Ansi[i];
            t["bright" + char.ToUpperInvariant(names[i][0]) + names[i][1..]] = d.Ansi[i + 8];
        }
        return t;
    }
}
