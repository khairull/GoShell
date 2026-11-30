using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Text;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Storage.Pickers;
using uniffi.goshell_core;

namespace GoShell.Views;

/// <summary>
/// Visualisasi skema database interaktif (WebView2 + SVG): ERD (Crow's Foot), UML Class, Alur Data, Skema Ringkas.
/// Posisi tabel, warna, grup, dan keterangan tabel/kolom disimpan per koneksi di vault (ikut sync).
/// Ekspor: PNG, SVG, PDF, Mermaid, DBML, DDL lengkap, Kamus Data (Markdown & Word), serta snapshot skema.
/// </summary>
internal sealed class DbDiagramView : Grid
{
    private const int MaxShown = 300;
    private static readonly string[] Palette = ["#14B8A6", "#3B82F6", "#8B5CF6", "#EC4899", "#F97316", "#EAB308", "#22C55E", "#EF4444", "#64748B"];

    private readonly DbWorkspace _ws;
    private readonly SchemaSnapshot _snap;
    private readonly DbDiagramMeta _meta;
    private readonly WebView2 _web = new();
    private string _mode = "erd"; // erd | uml | bpmn | compact
    private string _filter = "";
    private bool _ready;
    private int _layoutGen;
    private TaskCompletionSource<string>? _exportTcs;

    private static AppModel M => App.Model;

    public DbDiagramView(DbWorkspace ws, SchemaSnapshot snap)
    {
        _ws = ws;
        _snap = snap;
        _meta = DbMetaStore.Get(ws.Conn.Id, snap.Database);

        var modeSeg = Ui.Segmented(["ERD", "UML Class", "Alur / BPMN", "Ringkas"], 0, i =>
        {
            _mode = i switch { 1 => "uml", 2 => "bpmn", 3 => "compact", _ => "erd" };
            PushData();
        });
        modeSeg.Width = 360;

        var zoomIn = Ui.IconBtn(G.Add, "Perbesar", () => Exec("window.diagramZoom && window.diagramZoom(1.18)"));
        var zoomOut = Ui.IconBtn("", "Perkecil", () => Exec("window.diagramZoom && window.diagramZoom(0.85)"));
        var fit = Ui.Secondary("Pas Layar", null, () => Exec("window.diagramFit && window.diagramFit()"));

        var layoutBtn = Menu("Tata Letak", G.Structure, m =>
        {
            Item(m, "Atur ulang posisi otomatis", G.Refresh, async () =>
            {
                if (_meta.Positions.Count > 0 && !await Ui.Confirm("Atur ulang tata letak?", "Posisi tabel yang sudah disimpan untuk database ini akan dihapus.", "Atur ulang")) return;
                _meta.Positions.Clear();
                DbMetaStore.Save(_meta);
                _layoutGen++;
                PushData();
            });
            Item(m, "Hapus semua warna & grup", G.Delete, async () =>
            {
                if (!await Ui.Confirm("Hapus warna & grup?", "Warna dan grup semua tabel di database ini dikembalikan ke bawaan. Keterangan tetap.", "Hapus")) return;
                _meta.Colors.Clear(); _meta.Groups.Clear();
                DbMetaStore.Save(_meta);
                PushData();
            });
        });

        var exportBtn = Menu("Ekspor", G.Export, m =>
        {
            Item(m, "Gambar (PNG)…", G.Sparkle, ExportPng);
            Item(m, "Vektor (SVG)…", G.Code, ExportSvg);
            Item(m, "Dokumen diagram (PDF)…", G.Document, ExportPdf);
            m.Items.Add(new MenuFlyoutSeparator());
            Item(m, "Kamus Data — Word (.docx)…", G.Document, () => ExportText(".docx", "Dokumen Word", "kamus-data", () => SchemaDocx.KamusData(_snap, _meta)));
            Item(m, "Kamus Data — Markdown (.md)…", G.Document, () => ExportText(".md", "Markdown", "kamus-data", () => Encoding.UTF8.GetBytes(SchemaExport.ToMarkdown(_snap, _meta))));
            Item(m, "DBML (dbdiagram.io / dbdocs)…", G.Code, () => ExportText(".dbml", "DBML", "skema", () => Encoding.UTF8.GetBytes(SchemaExport.ToDbml(_snap, _meta))));
            Item(m, "DDL semua tabel (.sql)…", G.Database, ExportDdl);
            m.Items.Add(new MenuFlyoutSeparator());
            Item(m, "Salin Mermaid", G.Copy, () => { Ui.CopyText(BuildMermaid()); M.Flash("Diagram Mermaid disalin ke clipboard"); return Task.CompletedTask; });
        });

        var snapBtn = Ui.Secondary("Snapshot", G.History, () => _ = TakeSnapshot());
        ToolTipService.SetToolTip(snapBtn, "Simpan potret skema saat ini untuk dibandingkan nanti (Schema Diff)");

        var filterBox = Ui.Field("Filter tabel / grup…", "", width: 170);
        filterBox.TextChanged += (_, _) => { _filter = filterBox.Text.Trim(); PushData(); };

        var shownCount = Math.Min(snap.Tables.Count, MaxShown);
        var rels = snap.Tables.Sum(t => t.ForeignKeys.Count);
        var statsText = $"{snap.Tables.Count} tabel · {rels} relasi · klik ganda tabel: warna, grup & keterangan";
        if (snap.Tables.Count > MaxShown) statsText = $"{shownCount} dari {snap.Tables.Count} tabel ditampilkan (pakai filter) · {rels} relasi";
        var stats = Ui.Secondary(statsText, 11.5);
        if (snap.Warnings.Count > 0) ToolTipService.SetToolTip(stats, string.Join("\n", snap.Warnings));

        var toolbar = Ui.Columns("Auto,Auto,*,Auto", 10,
            modeSeg,
            filterBox,
            stats.With(s => { s.HorizontalAlignment = HorizontalAlignment.Center; s.TextTrimming = TextTrimming.CharacterEllipsis; }),
            Ui.Row(6, zoomOut, zoomIn, fit, layoutBtn, snapBtn, exportBtn));

        var webHost = new Border
        {
            CornerRadius = new CornerRadius(12),
            BorderBrush = Theme.CardStroke,
            BorderThickness = new Thickness(1),
            Child = _web,
        };

        var root = Ui.Rows("Auto,*", 10, toolbar, webHost);
        Children.Add(root);
        Loaded += async (_, _) => await InitWeb();
    }

    private static DropDownButton Menu(string label, string glyph, Action<MenuFlyout> fill)
    {
        var b = new DropDownButton
        {
            Content = Ui.Row(6, Ui.Icon(glyph, 13, Theme.Text), Ui.Text(label, 13, FontWeights.SemiBold)),
            Background = Theme.Ink(0.07),
            BorderBrush = Theme.Ink(0.08),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 6, 12, 7),
        };
        var m = new MenuFlyout();
        fill(m);
        b.Flyout = m;
        return b;
    }

    private static void Item(MenuFlyout m, string label, string glyph, Func<Task> act)
    {
        var mi = new MenuFlyoutItem { Text = label, Icon = new FontIcon { Glyph = glyph } };
        mi.Click += (_, _) => _ = Guard(act);
        m.Items.Add(mi);
    }

    private static async Task Guard(Func<Task> act)
    {
        try { await act(); }
        catch (Exception e) { M.Flash(Errors.Text(e)); }
    }

    private async Task InitWeb()
    {
        if (_ready) return;
        try
        {
            await _web.EnsureCoreWebView2Async();
            _web.CoreWebView2.Settings.AreDefaultContextMenusEnabled = false;
            _web.CoreWebView2.Settings.AreDevToolsEnabled = false;
            _web.CoreWebView2.WebMessageReceived += (_, e) =>
            {
                try
                {
                    using var doc = JsonDocument.Parse(e.WebMessageAsJson);
                    var root = doc.RootElement;
                    switch (root.GetProperty("t").GetString())
                    {
                        case "svg" or "png":
                            _exportTcs?.TrySetResult(root.GetProperty("data").GetString() ?? "");
                            break;
                        case "pos":
                            // Posisi akhir setelah tabel diseret → simpan (ditunda sebentar agar tidak menulis vault terus-menerus)
                            foreach (var p in root.GetProperty("items").EnumerateArray())
                                _meta.Positions[p.GetProperty("name").GetString() ?? ""] =
                                    new DiagramPos { X = Math.Round(p.GetProperty("x").GetDouble()), Y = Math.Round(p.GetProperty("y").GetDouble()) };
                            DbMetaStore.Save(_meta, debounce: true);
                            break;
                        case "edit":
                            if (root.GetProperty("name").GetString() is { Length: > 0 } name) { var editTask = EditTable(name); }
                            break;
                    }
                }
                catch { }
            };
            _web.CoreWebView2.NavigationCompleted += (_, _) => { _ready = true; PushData(); };
            _web.NavigateToString(BuildHtml());
        }
        catch (Exception e) { M.Flash("Gagal memuat tampilan diagram: " + Errors.Text(e)); }
    }

    private void Exec(string js)
    {
        if (_ready && _web.CoreWebView2 != null) _ = _web.CoreWebView2.ExecuteScriptAsync(js);
    }

    private string GroupOf(SnapTable t) => _meta.Groups.TryGetValue(t.Name, out var g) ? g : "";

    private void PushData()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var shown = (string.IsNullOrEmpty(_filter)
                ? _snap.Tables
                : _snap.Tables.Where(t => t.Name.Contains(_filter, StringComparison.OrdinalIgnoreCase) || GroupOf(t).Contains(_filter, StringComparison.OrdinalIgnoreCase)))
            .Take(MaxShown).ToList();
        var names = shown.Select(t => t.Name).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var payload = JsonSerializer.Serialize(new
        {
            db = $"{_snap.Database}:{_filter}:{_layoutGen}",
            mode = _mode,
            dark = M.IsDark,
            tables = shown.Select(t =>
            {
                var fk = t.ForeignKeys.Select(f => f.Column.ToLowerInvariant()).ToHashSet();
                return new
                {
                    name = t.Name,
                    isView = t.IsView,
                    color = _meta.Colors.TryGetValue(t.Name, out var c) ? c : null,
                    group = GroupOf(t),
                    note = _meta.TableNote(t.Name) ?? t.Comment,
                    cols = t.Columns.Select(col => new
                    {
                        name = col.Name, type = col.Type, pk = col.IsPk, fk = fk.Contains(col.Name.ToLowerInvariant()), nullable = col.Nullable,
                        note = _meta.ColumnNote(t.Name, col.Name) ?? col.Comment,
                    }),
                };
            }),
            relations = shown.SelectMany(t => t.ForeignKeys.Where(f => names.Contains(f.RefTable))
                .Select(f => new { from = t.Name, fromCol = f.Column, to = f.RefTable, toCol = f.RefColumn, name = f.Name })),
            pos = _meta.Positions.Where(p => names.Contains(p.Key)).ToDictionary(p => p.Key, p => new { x = p.Value.X, y = p.Value.Y }),
        });
        _ = _web.CoreWebView2.ExecuteScriptAsync($"window.renderDiagram({payload});");
    }

    // MARK: Warna, grup & keterangan

    private async Task EditTable(string name)
    {
        var t = _snap.Tables.FirstOrDefault(x => x.Name.Equals(name, StringComparison.OrdinalIgnoreCase));
        if (t == null) return;
        string? color = _meta.Colors.TryGetValue(t.Name, out var c0) ? c0 : null;

        var swatches = Ui.Row(6);
        void RenderSwatches()
        {
            swatches.Children.Clear();
            Button Sw(string? hex)
            {
                var sel = string.Equals(hex, color, StringComparison.OrdinalIgnoreCase);
                var b = new Button
                {
                    Width = 26, Height = 26, Padding = new Thickness(0), CornerRadius = new CornerRadius(13),
                    Background = hex == null ? Theme.Ink(0.06) : Theme.Brush(hex),
                    BorderBrush = sel ? Theme.Brush(M.IsDark ? "#FFFFFF" : "#0F172A") : Theme.Ink(0.15),
                    BorderThickness = new Thickness(sel ? 2.5 : 1),
                    Content = hex == null ? Ui.Icon(G.Close, 10, Theme.Text2) : null,
                };
                ToolTipService.SetToolTip(b, hex == null ? "Warna bawaan" : hex);
                b.Click += (_, _) => { color = hex; RenderSwatches(); };
                return b;
            }
            swatches.Children.Add(Sw(null));
            foreach (var p in Palette) swatches.Children.Add(Sw(p));
        }
        RenderSwatches();

        var groups = _meta.Groups.Values.Where(g => g.Length > 0).Distinct(StringComparer.OrdinalIgnoreCase).OrderBy(g => g).ToList();
        var groupBox = new AutoSuggestBox
        {
            PlaceholderText = "mis. Kepegawaian, Referensi, Log (kosongkan bila tanpa grup)",
            Text = GroupOf(t),
            ItemsSource = groups,
            HorizontalAlignment = HorizontalAlignment.Stretch,
        };
        groupBox.TextChanged += (s, e) =>
        {
            if (e.Reason == AutoSuggestionBoxTextChangeReason.UserInput)
                s.ItemsSource = groups.Where(g => g.Contains(s.Text, StringComparison.OrdinalIgnoreCase)).ToList();
        };

        var tableNote = new TextBox
        {
            AcceptsReturn = true, TextWrapping = TextWrapping.Wrap, MinHeight = 60,
            Text = _meta.TableNote(t.Name) ?? "",
            PlaceholderText = t.Comment is { Length: > 0 } tc ? $"Komentar database: {tc}" : "Fungsi tabel ini, sumber data, pemilik, dsb.",
        };

        var colBoxes = new List<(SnapColumn Col, TextBox Box)>();
        var colList = Ui.Col(6);
        foreach (var col in t.Columns)
        {
            var box = new TextBox
            {
                Text = _meta.ColumnNote(t.Name, col.Name) ?? "",
                PlaceholderText = col.Comment is { Length: > 0 } cc ? cc : "Keterangan kolom…",
                FontSize = 12.5,
            };
            colBoxes.Add((col, box));
            var label = Ui.Col(0,
                Ui.Text((col.IsPk ? "🔑 " : "") + col.Name, 12.5, FontWeights.SemiBold).With(x => x.TextTrimming = TextTrimming.CharacterEllipsis),
                Ui.Secondary(col.Type, 11).With(x => { x.FontFamily = Theme.MonoFont; x.TextTrimming = TextTrimming.CharacterEllipsis; }));
            colList.Children.Add(Ui.Columns("170,*", 10, label, box));
        }

        var body = Ui.Col(10,
            Ui.Caps("Warna"), swatches,
            Ui.Caps("Grup"), groupBox,
            Ui.Caps("Keterangan tabel"), tableNote,
            Ui.Caps($"Keterangan kolom ({t.Columns.Count})"),
            new ScrollViewer { Content = colList, MaxHeight = 260 },
            Ui.Secondary("Tersimpan terenkripsi di vault & ikut sinkron. Keterangan dipakai juga di Kamus Data. Komentar asli di database tidak diubah.", 11.5, true));
        body.Width = 520;
        var dlg = Ui.Dialog(t.Name, new ScrollViewer { Content = body, MaxHeight = 620 }, "Simpan");
        if (await dlg.ShowAsync() != ContentDialogResult.Primary) return;

        _meta.SetOrRemove(_meta.Colors, t.Name, color);
        _meta.SetOrRemove(_meta.Groups, t.Name, groupBox.Text);
        _meta.SetOrRemove(_meta.TableNotes, t.Name, tableNote.Text);
        foreach (var (col, box) in colBoxes) _meta.SetOrRemove(_meta.ColumnNotes, t.Name + "." + col.Name, box.Text);
        DbMetaStore.Save(_meta);
        PushData();
        M.Flash($"Tabel {t.Name} diperbarui");
    }

    // MARK: Ekspor

    private async Task<string?> PickSave(string ext, string desc, string suffix)
    {
        var picker = new FileSavePicker { SuggestedFileName = $"{_snap.Database}-{suffix}" };
        picker.FileTypeChoices.Add(desc, [ext]);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        var f = await picker.PickSaveFileAsync();
        return f?.Path;
    }

    private async Task ExportText(string ext, string desc, string suffix, Func<byte[]> build)
    {
        var path = await PickSave(ext, desc, suffix);
        if (path == null) return;
        await File.WriteAllBytesAsync(path, build());
        M.Flash($"Disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportDdl()
    {
        var path = await PickSave(".sql", "SQL", "ddl");
        if (path == null) return;
        M.Flash("Menyusun DDL semua tabel…");
        var sql = await _ws.FullDdlAsync(_snap.Database, _snap);
        await File.WriteAllTextAsync(path, sql, new UTF8Encoding(false));
        M.Flash($"DDL {_snap.Tables.Count} tabel disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportSvg()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".svg", "SVG Vector Image", _mode);
        if (path == null) return;
        _exportTcs = new TaskCompletionSource<string>();
        await _web.CoreWebView2.ExecuteScriptAsync("window.exportSvg();");
        var svg = await _exportTcs.Task.WaitAsync(TimeSpan.FromSeconds(10));
        await File.WriteAllTextAsync(path, svg, Encoding.UTF8);
        M.Flash($"Diagram SVG disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportPng()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".png", "PNG Image", _mode);
        if (path == null) return;
        _exportTcs = new TaskCompletionSource<string>();
        await _web.CoreWebView2.ExecuteScriptAsync("window.exportPng();");
        var b64 = await _exportTcs.Task.WaitAsync(TimeSpan.FromSeconds(15));
        if (b64.Contains(',')) b64 = b64[(b64.IndexOf(',') + 1)..];
        await File.WriteAllBytesAsync(path, Convert.FromBase64String(b64));
        M.Flash($"Diagram PNG disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportPdf()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".pdf", "PDF Document", _mode);
        if (path == null) return;
        await _web.CoreWebView2.ExecuteScriptAsync("window.diagramFit && window.diagramFit();");
        await Task.Delay(150);
        var settings = _web.CoreWebView2.Environment.CreatePrintSettings();
        settings.Orientation = Microsoft.Web.WebView2.Core.CoreWebView2PrintOrientation.Landscape;
        settings.ShouldPrintBackgrounds = true;
        var ok = await _web.CoreWebView2.PrintToPdfAsync(path, settings);
        M.Flash(ok ? $"Diagram PDF disimpan ke {Path.GetFileName(path)}" : "Gagal mengekspor PDF");
    }

    private async Task TakeSnapshot()
    {
        var label = Ui.Field("Label (opsional), mis. Sebelum rilis v2.3", "");
        var d = Ui.Dialog("Simpan snapshot skema", Ui.Col(8,
            Ui.Secondary($"{_snap.Database} · {_snap.Tables.Count} tabel · {_ws.Conn.Title()}", 12.5, true),
            label,
            Ui.Secondary("Snapshot berisi struktur saja (tanpa data & tanpa kredensial), disimpan di PC ini. Bandingkan lewat tombol Schema Diff.", 11.5, true)).With(c => c.Width = 420), "Simpan");
        if (await d.ShowAsync() != ContentDialogResult.Primary) return;
        // Ambil ulang agar snapshot mencerminkan kondisi terkini
        var fresh = await _ws.CaptureSchemaAsync(_snap.Database);
        fresh.Label = label.Text.Trim();
        SchemaSnapshotStore.Save(fresh, _ws.Conn.Id);
        M.Flash($"Snapshot skema {_snap.Database} disimpan");
    }

    private string BuildMermaid()
    {
        static string SafeId(string s) => new(s.Select(ch => char.IsLetterOrDigit(ch) || ch == '_' ? ch : '_').ToArray());
        static string SafeType(string s) => SafeId(s.Split('(')[0].Trim());
        var tables = _snap.Tables;
        var rels = tables.SelectMany(t => t.ForeignKeys.Select(f => (t, f))).ToList();
        var sb = new StringBuilder();
        if (_mode == "uml")
        {
            sb.AppendLine("classDiagram");
            foreach (var t in tables)
            {
                sb.AppendLine($"  class {SafeId(t.Name)} {{");
                foreach (var c in t.Columns) sb.AppendLine($"    +{c.Type} {c.Name}");
                sb.AppendLine("  }");
            }
            foreach (var (t, f) in rels) sb.AppendLine($"  {SafeId(t.Name)} --> {SafeId(f.RefTable)} : {f.Column}");
        }
        else if (_mode == "bpmn")
        {
            sb.AppendLine("flowchart LR");
            foreach (var t in tables) sb.AppendLine($"  {SafeId(t.Name)}[\"{t.Name} ({t.Columns.Count} kolom)\"]");
            foreach (var (t, f) in rels) sb.AppendLine($"  {SafeId(f.RefTable)} -->|{f.Column}| {SafeId(t.Name)}");
        }
        else
        {
            sb.AppendLine("erDiagram");
            foreach (var t in tables)
            {
                var fk = t.ForeignKeys.Select(f => f.Column.ToLowerInvariant()).ToHashSet();
                sb.AppendLine($"  {SafeId(t.Name)} {{");
                foreach (var c in t.Columns)
                {
                    var key = c.IsPk ? " PK" : fk.Contains(c.Name.ToLowerInvariant()) ? " FK" : "";
                    sb.AppendLine($"    {SafeType(c.Type)} {SafeId(c.Name)}{key}");
                }
                sb.AppendLine("  }");
            }
            foreach (var (t, f) in rels) sb.AppendLine($"  {SafeId(f.RefTable)} ||--o{{ {SafeId(t.Name)} : \"{f.Column}\"");
        }
        return sb.ToString();
    }

    private static string BuildHtml() => """
<!doctype html>
<html>
<head>
<meta charset="utf-8"/>
<style>
  html,body { margin:0; padding:0; width:100%; height:100%; overflow:hidden; font-family: 'Segoe UI', system-ui, sans-serif; user-select:none; }
  svg { width:100%; height:100%; cursor:grab; display:block; }
  svg:active { cursor:grabbing; }
</style>
</head>
<body>
<svg id="svg" xmlns="http://www.w3.org/2000/svg">
  <defs>
    <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="#38bdf8"/>
    </marker>
    <marker id="crow" viewBox="0 0 12 12" refX="10" refY="6" markerWidth="10" markerHeight="10" orient="auto-start-reverse">
      <path d="M 0 6 L 10 1 M 0 6 L 10 6 M 0 6 L 10 11" stroke="#38bdf8" stroke-width="1.5" fill="none"/>
    </marker>
    <marker id="one" viewBox="0 0 10 10" refX="5" refY="5" markerWidth="8" markerHeight="8" orient="auto">
      <path d="M 5 1 L 5 9" stroke="#38bdf8" stroke-width="1.8"/>
    </marker>
  </defs>
  <g id="vp"></g>
</svg>
<script>
const svg = document.getElementById('svg');
const vp = document.getElementById('vp');
let state = { tx: 40, ty: 40, s: 1, nodes: [], rels: [], mode: 'erd', dark: true, db: '' };
let dragNode = null, panStart = null, moved = false;

function applyVp() { vp.setAttribute('transform', `translate(${state.tx},${state.ty}) scale(${state.s})`); }
window.diagramZoom = (f) => { state.s = Math.max(0.15, Math.min(3, state.s * f)); applyVp(); };
window.diagramFit = () => {
  if (!state.nodes.length) return;
  const minX = Math.min(...state.nodes.map(n => n.x)) - 30, minY = Math.min(...state.nodes.map(n => n.y)) - 40;
  const maxX = Math.max(...state.nodes.map(n => n.x + n.w)) + 30;
  const maxY = Math.max(...state.nodes.map(n => n.y + n.h)) + 30;
  const vw = svg.clientWidth || 900, vh = svg.clientHeight || 600;
  state.s = Math.min(1.1, Math.max(0.15, Math.min(vw / (maxX - minX), vh / (maxY - minY))));
  state.tx = (vw - (maxX - minX) * state.s) / 2 - minX * state.s;
  state.ty = Math.max(10, (vh - (maxY - minY) * state.s) / 2) - minY * state.s;
  applyVp();
};

function esc(s) { return String(s||'').replace(/[&<>"]/g, m => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[m])); }
function trunc(s, n) { s = String(s||''); return s.length > n ? s.slice(0, n - 1) + '…' : s; }
function tint(hex, a) {
  const h = hex.replace('#',''); const r = parseInt(h.slice(0,2),16), g = parseInt(h.slice(2,4),16), b = parseInt(h.slice(4,6),16);
  return `rgba(${r},${g},${b},${a})`;
}

function nodeSize(t, mode) {
  const shownCols = mode === 'compact' ? t.cols.slice(0, 6) : mode === 'bpmn' ? t.cols.filter(c => c.pk || c.fk).slice(0, 6) : t.cols;
  const noteH = t.note && mode !== 'bpmn' ? 16 : 0;
  const headH = (mode === 'uml' ? 44 : 34) + noteH;
  const h = headH + Math.max(1, shownCols.length) * 22 + (shownCols.length < t.cols.length ? 20 : 10);
  return { shownCols, headH, noteH, h };
}

function layout(data) {
  const mode = data.mode || 'erd';
  const colW = mode === 'compact' ? 210 : 250;
  const gapX = mode === 'bpmn' ? 90 : 54, gapY = 44;
  // Kelompokkan tabel ber-grup berdekatan
  const tables = [...data.tables].sort((a, b) => (a.group || '￿').localeCompare(b.group || '￿'));
  if (mode === 'bpmn') {
    const inDeg = {}; tables.forEach(t => inDeg[t.name] = 0);
    data.relations.forEach(r => { if (inDeg[r.from] !== undefined) inDeg[r.from]++; });
    tables.sort((a, b) => (inDeg[a.name]||0) - (inDeg[b.name]||0));
  }
  const pos = mode === 'bpmn' ? {} : (data.pos || {});
  const saved = tables.filter(t => pos[t.name]);
  const free = tables.filter(t => !pos[t.name]);
  const perRow = Math.max(2, Math.ceil(Math.sqrt(free.length || 1)));
  const nodes = [];
  for (const t of saved) {
    const s = nodeSize(t, mode);
    nodes.push({ ...t, ...s, x: pos[t.name].x, y: pos[t.name].y, w: colW });
  }
  // Tabel baru (belum punya posisi) ditaruh di bawah tabel yang sudah diatur
  let rowY = saved.length ? Math.max(...nodes.map(n => n.y + n.h)) + 70 : 20, rowMaxH = 0;
  const startX = saved.length ? Math.min(...nodes.map(n => n.x)) : 20;
  free.forEach((t, i) => {
    const col = i % perRow;
    if (col === 0 && i > 0) { rowY += rowMaxH + gapY; rowMaxH = 0; }
    const s = nodeSize(t, mode);
    rowMaxH = Math.max(rowMaxH, s.h);
    nodes.push({ ...t, ...s, x: startX + col * (colW + gapX), y: rowY, w: colW });
  });
  return nodes;
}

function draw() {
  const dark = state.dark;
  document.body.style.background = dark ? '#0d1117' : '#f8fafc';
  const cardBg = dark ? '#161b22' : '#ffffff';
  const cardStroke = dark ? '#30363d' : '#cbd5e1';
  const baseHead = state.mode === 'uml' ? (dark ? '#1f2937' : '#e0e7ff') : state.mode === 'bpmn' ? (dark ? '#0f2942' : '#dbeafe') : (dark ? '#1c2433' : '#f1f5f9');
  const txt = dark ? '#e6edf3' : '#0f172a';
  const txt2 = dark ? '#8b949e' : '#475569';
  const byName = Object.fromEntries(state.nodes.map(n => [n.name, n]));

  let html = '';
  // Bingkai grup (di belakang tabel)
  const groups = {};
  for (const n of state.nodes) if (n.group) (groups[n.group] = groups[n.group] || []).push(n);
  for (const [g, ns] of Object.entries(groups)) {
    const x1 = Math.min(...ns.map(n => n.x)) - 16, y1 = Math.min(...ns.map(n => n.y)) - 34;
    const x2 = Math.max(...ns.map(n => n.x + n.w)) + 16, y2 = Math.max(...ns.map(n => n.y + n.h)) + 16;
    const c = (ns.find(n => n.color) || {}).color || (dark ? '#64748b' : '#94a3b8');
    html += `<rect x="${x1}" y="${y1}" width="${x2-x1}" height="${y2-y1}" rx="14" fill="${tint(c, dark ? 0.07 : 0.06)}" stroke="${tint(c, 0.45)}" stroke-width="1.2" stroke-dasharray="6 4"/>`;
    html += `<text x="${x1 + 14}" y="${y1 + 21}" font-size="12.5" font-weight="700" fill="${tint(c, 0.95)}">${esc(g)} · ${ns.length}</text>`;
  }
  // Relasi
  for (const r of state.rels) {
    const a = byName[r.from], b = byName[r.to];
    if (!a || !b) continue;
    const ax = a.x + a.w / 2, ay = a.y + a.h / 2;
    const bx = b.x + b.w / 2, by = b.y + b.h / 2;
    const x1 = ax < bx ? a.x + a.w : a.x, x2 = ax < bx ? b.x : b.x + b.w;
    const mx = (x1 + x2) / 2;
    const d = `M ${x1} ${ay} C ${mx} ${ay}, ${mx} ${by}, ${x2} ${by}`;
    const mStart = state.mode === 'erd' ? 'url(#crow)' : '';
    const mEnd = state.mode === 'erd' ? 'url(#one)' : 'url(#arrow)';
    html += `<path d="${d}" fill="none" stroke="#38bdf8" stroke-width="1.6" stroke-opacity="0.75" marker-start="${mStart}" marker-end="${mEnd}"/>`;
    html += `<text x="${mx}" y="${(ay+by)/2 - 5}" font-size="10" fill="${txt2}" text-anchor="middle">${esc(r.fromCol)} → ${esc(r.toCol)}</text>`;
  }
  // Tabel
  for (const n of state.nodes) {
    const rx = state.mode === 'bpmn' ? 14 : state.mode === 'uml' ? 2 : 9;
    const accent = n.color || (n.isView ? '#a855f7' : state.mode === 'uml' ? '#6366f1' : state.mode === 'bpmn' ? '#0ea5e9' : '#14b8a6');
    const headBg = n.color ? tint(n.color, dark ? 0.22 : 0.16) : baseHead;
    html += `<g class="node" data-name="${esc(n.name)}" transform="translate(${n.x},${n.y})" style="cursor:move">`;
    html += `<title>${esc(n.name)}${n.note ? '\n' + esc(n.note) : ''}\n(klik ganda untuk warna, grup & keterangan)</title>`;
    html += `<rect width="${n.w}" height="${n.h}" rx="${rx}" fill="${cardBg}" stroke="${n.color ? tint(n.color, 0.7) : cardStroke}" stroke-width="1.2"/>`;
    html += `<rect width="${n.w}" height="${n.headH}" rx="${rx}" fill="${headBg}"/>`;
    html += `<rect y="${n.headH - 6}" width="${n.w}" height="6" fill="${headBg}"/>`;
    html += `<rect width="4" height="${n.headH}" rx="2" fill="${accent}"/>`;
    if (state.mode === 'uml') {
      html += `<text x="${n.w/2}" y="15" font-size="9.5" fill="${txt2}" text-anchor="middle">&lt;&lt;${n.isView ? 'view' : 'entity'}&gt;&gt;</text>`;
      html += `<text x="${n.w/2}" y="33" font-size="13" font-weight="700" fill="${txt}" text-anchor="middle">${esc(trunc(n.name, 30))}</text>`;
    } else {
      html += `<text x="14" y="22" font-size="13" font-weight="700" fill="${txt}">${esc(trunc(n.name, 26))}</text>`;
      html += `<text x="${n.w - 10}" y="21" font-size="10" fill="${txt2}" text-anchor="end">${n.cols.length} kol</text>`;
    }
    if (n.noteH) html += `<text x="14" y="${n.headH - 8}" font-size="10.5" font-style="italic" fill="${txt2}">${esc(trunc(n.note, 40))}</text>`;
    html += `<line x1="0" y1="${n.headH}" x2="${n.w}" y2="${n.headH}" stroke="${cardStroke}" stroke-width="1"/>`;
    let y = n.headH + 17;
    for (const c of n.shownCols) {
      const badge = c.pk ? 'PK' : c.fk ? 'FK' : '';
      const bColor = c.pk ? '#f59e0b' : '#38bdf8';
      html += `<g>${c.note ? `<title>${esc(c.name)}: ${esc(c.note)}</title>` : ''}`;
      if (badge) html += `<text x="10" y="${y}" font-size="9.5" font-weight="700" fill="${bColor}">${badge}</text>`;
      const nameX = badge ? 30 : 12;
      const prefix = state.mode === 'uml' ? '+ ' : '';
      html += `<text x="${nameX}" y="${y}" font-size="11.5" fill="${txt}">${esc(trunc(prefix + c.name, 24))}${c.note ? ' <tspan fill="' + txt2 + '">ⓘ</tspan>' : ''}</text>`;
      html += `<text x="${n.w - 10}" y="${y}" font-size="10.5" fill="${txt2}" text-anchor="end" font-family="Consolas,monospace">${esc(c.type.slice(0, 16))}</text>`;
      html += `</g>`;
      y += 22;
    }
    if (n.shownCols.length < n.cols.length) {
      html += `<text x="12" y="${y}" font-size="10" fill="${txt2}" font-style="italic">+ ${n.cols.length - n.shownCols.length} kolom lainnya…</text>`;
    }
    html += `</g>`;
  }
  vp.innerHTML = html;
  applyVp();
}

window.renderDiagram = (data) => {
  const prevPos = Object.fromEntries(state.nodes.map(n => [n.name, { x: n.x, y: n.y }]));
  const sameDb = state.db === data.db && state.mode === data.mode;
  state.db = data.db; state.mode = data.mode; state.dark = data.dark; state.rels = data.relations || [];
  state.nodes = layout(data);
  if (sameDb && data.mode === 'bpmn') state.nodes.forEach(n => { if (prevPos[n.name]) { n.x = prevPos[n.name].x; n.y = prevPos[n.name].y; } });
  draw();
  if (!sameDb) window.diagramFit();
};

function buildStandaloneSvg() {
  const minX = Math.min(0, ...state.nodes.map(n => n.x)) - 40, minY = Math.min(0, ...state.nodes.map(n => n.y)) - 50;
  const maxX = Math.max(400, ...state.nodes.map(n => n.x + n.w)) + 40;
  const maxY = Math.max(300, ...state.nodes.map(n => n.y + n.h)) + 40;
  const w = maxX - minX, h = maxY - minY;
  const bg = state.dark ? '#0d1117' : '#ffffff';
  const defs = svg.querySelector('defs').outerHTML;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="${minX} ${minY} ${w} ${h}" style="font-family:Segoe UI,system-ui,sans-serif">${defs}<rect x="${minX}" y="${minY}" width="${w}" height="${h}" fill="${bg}"/><g>${vp.innerHTML}</g></svg>`;
}

window.exportSvg = () => {
  window.chrome.webview.postMessage({ t: 'svg', data: buildStandaloneSvg() });
};

window.exportPng = () => {
  const raw = buildStandaloneSvg();
  const img = new Image();
  const blob = new Blob([raw], { type: 'image/svg+xml;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  img.onload = () => {
    const scale = 2;
    const c = document.createElement('canvas');
    c.width = img.width * scale; c.height = img.height * scale;
    const ctx = c.getContext('2d');
    ctx.scale(scale, scale);
    ctx.drawImage(img, 0, 0);
    URL.revokeObjectURL(url);
    window.chrome.webview.postMessage({ t: 'png', data: c.toDataURL('image/png') });
  };
  img.src = url;
};

svg.addEventListener('wheel', (e) => {
  e.preventDefault();
  window.diagramZoom(e.deltaY < 0 ? 1.12 : 0.89);
}, { passive: false });

svg.addEventListener('dblclick', (e) => {
  const g = e.target.closest('.node');
  if (g) window.chrome.webview.postMessage({ t: 'edit', name: g.dataset.name });
});

svg.addEventListener('pointerdown', (e) => {
  moved = false;
  const g = e.target.closest('.node');
  if (g) {
    const n = state.nodes.find(x => x.name === g.dataset.name);
    if (n) dragNode = { n, ox: e.clientX, oy: e.clientY, sx: n.x, sy: n.y };
  } else {
    panStart = { ox: e.clientX, oy: e.clientY, tx: state.tx, ty: state.ty };
  }
});
window.addEventListener('pointermove', (e) => {
  if (dragNode) {
    if (Math.abs(e.clientX - dragNode.ox) + Math.abs(e.clientY - dragNode.oy) > 2) moved = true;
    dragNode.n.x = dragNode.sx + (e.clientX - dragNode.ox) / state.s;
    dragNode.n.y = dragNode.sy + (e.clientY - dragNode.oy) / state.s;
    draw();
  } else if (panStart) {
    state.tx = panStart.tx + (e.clientX - panStart.ox);
    state.ty = panStart.ty + (e.clientY - panStart.oy);
    applyVp();
  }
});
window.addEventListener('pointerup', () => {
  if (dragNode && moved && state.mode !== 'bpmn') {
    // Simpan posisi semua tabel yang tampil agar tata letak utuh di perangkat lain
    window.chrome.webview.postMessage({ t: 'pos', items: state.nodes.map(n => ({ name: n.name, x: n.x, y: n.y })) });
  }
  dragNode = null; panStart = null;
});
</script>
</body>
</html>
""";
}
