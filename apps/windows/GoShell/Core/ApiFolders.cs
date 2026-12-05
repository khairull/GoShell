using System;
using System.Collections.Generic;
using System.Linq;

namespace GoShell;

/// <summary>
/// Folder bertingkat API Client. Tidak ada struktur data baru: path folder disimpan di field `Collection` request,
/// segmen dipisah " / " (mis. "SIMPEG / Auth / Token"). Segmen pertama = koleksi. Format ini sama dengan yang sudah
/// dihasilkan impor Postman & OpenAPI sejak awal, jadi data lama otomatis tampil bertingkat, dan platform lain yang belum
/// mengenal folder tetap melihatnya sebagai nama koleksi biasa (tanpa kehilangan data).
/// </summary>
internal static class ApiFolders
{
    public const string Sep = " / ";
    public const string Default = "Umum";

    /// <summary>Segmen path (dipangkas, segmen kosong dibuang). Path kosong = koleksi "Umum".</summary>
    public static string[] Split(string? path)
    {
        var segs = (path ?? "").Split('/', StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
        return segs.Length == 0 ? [Default] : segs;
    }

    public static string Normalize(string? path) => string.Join(Sep, Split(path));

    public static string Join(string? parent, string child) =>
        string.IsNullOrWhiteSpace(parent) ? Normalize(child) : Normalize(parent + "/" + child);

    public static string Top(string? path) => Split(path)[0];

    public static string Leaf(string? path) => Split(path)[^1];

    /// <summary>Folder induk, atau null bila path sudah koleksi teratas.</summary>
    public static string? Parent(string? path)
    {
        var s = Split(path);
        return s.Length <= 1 ? null : string.Join(Sep, s[..^1]);
    }

    public static int Depth(string? path) => Split(path).Length - 1;

    public static bool SamePath(string? a, string? b) => string.Equals(Normalize(a), Normalize(b), StringComparison.OrdinalIgnoreCase);

    /// <summary>True bila path sama dengan folder atau berada di dalamnya (rekursif).</summary>
    public static bool IsUnder(string? path, string folder)
    {
        var p = Normalize(path);
        var f = Normalize(folder);
        return p.Equals(f, StringComparison.OrdinalIgnoreCase) || p.StartsWith(f + Sep, StringComparison.OrdinalIgnoreCase);
    }

    /// <summary>Ganti awalan folder lama dengan folder baru (untuk ganti nama / pindah folder). Path di luar folder tidak berubah.</summary>
    public static string Reparent(string? path, string oldFolder, string newFolder)
    {
        if (!IsUnder(path, oldFolder)) return Normalize(path);
        var rest = Split(path).Skip(Split(oldFolder).Length);
        return string.Join(Sep, Split(newFolder).Concat(rest));
    }

    /// <summary>Path relatif terhadap folder (segmen setelah folder); kosong bila request langsung di folder itu.</summary>
    public static string[] Relative(string? path, string folder) =>
        IsUnder(path, folder) ? Split(path).Skip(Split(folder).Length).ToArray() : Split(path);

    /// <summary>Semua folder yang ada (termasuk folder perantara), terurut alfabetis.</summary>
    public static List<string> AllFolders(IEnumerable<ApiRequestItem> requests)
    {
        // Dari pohon agar ejaan huruf sama dengan yang tampil di sidebar
        var list = new List<string>();
        void Walk(IEnumerable<ApiFolderNode> nodes)
        {
            foreach (var n in nodes) { list.Add(n.Path); Walk(n.Children); }
        }
        Walk(BuildTree(requests));
        list.Sort(StringComparer.OrdinalIgnoreCase);
        return list;
    }

    /// <summary>Pohon folder. Urutan koleksi, folder, dan request mengikuti urutan kemunculan di daftar request.</summary>
    public static List<ApiFolderNode> BuildTree(IEnumerable<ApiRequestItem> requests)
    {
        var roots = new List<ApiFolderNode>();
        foreach (var r in requests)
        {
            var segs = Split(r.Collection);
            var level = roots;
            ApiFolderNode? node = null;
            for (int i = 0; i < segs.Length; i++)
            {
                var name = segs[i];
                var parent = node;
                node = level.FirstOrDefault(n => n.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
                if (node == null)
                {
                    // Path dari node induk yang sudah ada: ejaan huruf mengikuti kemunculan pertama
                    node = new ApiFolderNode(name, parent == null ? name : parent.Path + Sep + name);
                    level.Add(node);
                }
                level = node.Children;
            }
            node!.Requests.Add(r);
        }
        return roots;
    }
}

internal sealed class ApiFolderNode(string name, string path)
{
    public string Name { get; } = name;
    public string Path { get; } = path;
    public List<ApiFolderNode> Children { get; } = [];
    public List<ApiRequestItem> Requests { get; } = [];

    /// <summary>Semua request di folder ini dan subfoldernya (urutan tampil: request folder dulu, lalu subfolder).</summary>
    public List<ApiRequestItem> AllRequests()
    {
        var list = new List<ApiRequestItem>(Requests);
        foreach (var c in Children) list.AddRange(c.AllRequests());
        return list;
    }
}
