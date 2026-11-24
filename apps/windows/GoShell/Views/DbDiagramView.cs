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
/// Visualisasi skema database interaktif (WebView2 + SVG):
/// - ERD (Crow's Foot)
/// - UML Class Diagram
/// - Alur Data / BPMN-style (dependensi antar entitas)
/// - Skema Ringkas
/// Mendukung drag posisi tabel, zoom/pan, salin Mermaid, serta ekspor ke PNG, SVG, dan PDF (vektor).
/// </summary>
internal sealed class DbDiagramView : Grid
{
    public sealed record TableSchema(string Name, bool IsView, List<ColumnSchema> Columns);
    public sealed record ColumnSchema(string Name, string Type, bool IsPk, bool IsFk, bool Nullable);
    public sealed record Relation(string FromTable, string FromCol, string ToTable, string ToCol, string Name);

    private readonly string _dbName;
    private readonly List<TableSchema> _tables;
    private readonly List<Relation> _relations;
    private readonly WebView2 _web = new();
    private string _mode = "erd"; // erd | uml | bpmn | compact
    private string _filter = "";
    private bool _ready;
    private TaskCompletionSource<string>? _exportTcs;

    public DbDiagramView(string dbName, List<TableSchema> tables, List<Relation> relations)
    {
        _dbName = dbName;
        _tables = tables;
        _relations = relations;

        var modeSeg = Ui.Segmented(["ERD", "UML Class", "Alur / BPMN", "Ringkas"], 0, i =>
        {
            _mode = i switch { 1 => "uml", 2 => "bpmn", 3 => "compact", _ => "erd" };
            PushData();
        });
        modeSeg.Width = 360;

        var zoomIn = Ui.IconBtn(G.Add, "Perbesar", () => Exec("window.diagramZoom && window.diagramZoom(1.18)"));
        var zoomOut = Ui.IconBtn("\uE738", "Perkecil", () => Exec("window.diagramZoom && window.diagramZoom(0.85)"));
        var fit = Ui.Secondary("Pas Layar", null, () => Exec("window.diagramFit && window.diagramFit()"));
        var mermaid = Ui.Secondary("Salin Mermaid", G.Copy, () => { Ui.CopyText(BuildMermaid()); App.Model.Flash("Diagram Mermaid disalin ke clipboard"); });

        var exportBtn = new DropDownButton
        {
            Content = Ui.Row(6, Ui.Icon(G.Export, 13, Theme.Text), Ui.Text("Ekspor", 13, FontWeights.SemiBold)),
            Background = Theme.Ink(0.07),
            BorderBrush = Theme.Ink(0.08),
            BorderThickness = new Thickness(1),
            CornerRadius = new CornerRadius(8),
            Padding = new Thickness(12, 6, 12, 7),
        };
        var expMenu = new MenuFlyout();
        void AddExp(string label, string glyph, Func<Task> act)
        {
            var mi = new MenuFlyoutItem { Text = label, Icon = new FontIcon { Glyph = glyph } };
            mi.Click += (_, _) => _ = act();
            expMenu.Items.Add(mi);
        }
        AddExp("Ekspor Gambar (PNG)…", G.Sparkle, ExportPng);
        AddExp("Ekspor Vektor (SVG)…", G.Code, ExportSvg);
        AddExp("Ekspor Dokumen (PDF)…", G.Document, ExportPdf);
        exportBtn.Flyout = expMenu;

        var filterBox = Ui.Field("Filter tabel…", "", width: 170);
        filterBox.TextChanged += (_, _) => { _filter = filterBox.Text.Trim(); PushData(); };

        var stats = Ui.Secondary($"{tables.Count} tabel · {relations.Count} relasi · seret kotak & scroll untuk zoom", 11.5);
        var toolbar = Ui.Columns("Auto,Auto,*,Auto", 10,
            modeSeg,
            filterBox,
            stats.With(s => s.HorizontalAlignment = HorizontalAlignment.Center),
            Ui.Row(6, zoomOut, zoomIn, fit, mermaid, exportBtn));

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
                    var t = doc.RootElement.GetProperty("t").GetString();
                    if (t == "svg" || t == "png")
                        _exportTcs?.TrySetResult(doc.RootElement.GetProperty("data").GetString() ?? "");
                }
                catch { }
            };
            _web.CoreWebView2.NavigationCompleted += (_, _) => { _ready = true; PushData(); };
            _web.NavigateToString(BuildHtml());
        }
        catch (Exception e) { App.Model.Flash("Gagal memuat tampilan diagram: " + Errors.Text(e)); }
    }

    private void Exec(string js)
    {
        if (_ready && _web.CoreWebView2 != null) _ = _web.CoreWebView2.ExecuteScriptAsync(js);
    }

    private void PushData()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var shownTables = string.IsNullOrEmpty(_filter)
            ? _tables
            : _tables.Where(t => t.Name.Contains(_filter, StringComparison.OrdinalIgnoreCase)).ToList();
        var shownNames = shownTables.Select(t => t.Name).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var shownRels = _relations.Where(r => shownNames.Contains(r.FromTable) && shownNames.Contains(r.ToTable)).ToList();
        var payload = JsonSerializer.Serialize(new
        {
            db = _dbName + ":" + _filter,
            mode = _mode,
            dark = App.Model.IsDark,
            tables = shownTables.Select(t => new
            {
                name = t.Name,
                isView = t.IsView,
                cols = t.Columns.Select(c => new { name = c.Name, type = c.Type, pk = c.IsPk, fk = c.IsFk, nullable = c.Nullable })
            }),
            relations = shownRels.Select(r => new { from = r.FromTable, fromCol = r.FromCol, to = r.ToTable, toCol = r.ToCol, name = r.Name })
        });
        _ = _web.CoreWebView2.ExecuteScriptAsync($"window.renderDiagram({payload});");
    }

    private async Task<string?> PickSave(string ext, string desc)
    {
        var picker = new FileSavePicker { SuggestedFileName = $"{_dbName}-{_mode}" };
        picker.FileTypeChoices.Add(desc, [ext]);
        WinRT.Interop.InitializeWithWindow.Initialize(picker, App.Window!.Hwnd);
        var f = await picker.PickSaveFileAsync();
        return f?.Path;
    }

    private async Task ExportSvg()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".svg", "SVG Vector Image");
        if (path == null) return;
        _exportTcs = new TaskCompletionSource<string>();
        await _web.CoreWebView2.ExecuteScriptAsync("window.exportSvg();");
        var svg = await _exportTcs.Task.WaitAsync(TimeSpan.FromSeconds(10));
        await File.WriteAllTextAsync(path, svg, Encoding.UTF8);
        App.Model.Flash($"Diagram SVG disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportPng()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".png", "PNG Image");
        if (path == null) return;
        _exportTcs = new TaskCompletionSource<string>();
        await _web.CoreWebView2.ExecuteScriptAsync("window.exportPng();");
        var b64 = await _exportTcs.Task.WaitAsync(TimeSpan.FromSeconds(15));
        if (b64.Contains(',')) b64 = b64[(b64.IndexOf(',') + 1)..];
        await File.WriteAllBytesAsync(path, Convert.FromBase64String(b64));
        App.Model.Flash($"Diagram PNG disimpan ke {Path.GetFileName(path)}");
    }

    private async Task ExportPdf()
    {
        if (!_ready || _web.CoreWebView2 == null) return;
        var path = await PickSave(".pdf", "PDF Document");
        if (path == null) return;
        try
        {
            await _web.CoreWebView2.ExecuteScriptAsync("window.diagramFit && window.diagramFit();");
            await Task.Delay(150);
            var settings = _web.CoreWebView2.Environment.CreatePrintSettings();
            settings.Orientation = Microsoft.Web.WebView2.Core.CoreWebView2PrintOrientation.Landscape;
            settings.ShouldPrintBackgrounds = true;
            var ok = await _web.CoreWebView2.PrintToPdfAsync(path, settings);
            App.Model.Flash(ok ? $"Diagram PDF disimpan ke {Path.GetFileName(path)}" : "Gagal mengekspor PDF");
        }
        catch (Exception e) { App.Model.Flash("Gagal ekspor PDF: " + Errors.Text(e)); }
    }

    private string BuildMermaid()
    {
        var sb = new StringBuilder();
        if (_mode == "uml")
        {
            sb.AppendLine("classDiagram");
            foreach (var t in _tables)
            {
                sb.AppendLine($"  class {SafeId(t.Name)} {{");
                foreach (var c in t.Columns) sb.AppendLine($"    +{c.Type} {c.Name}");
                sb.AppendLine("  }");
            }
            foreach (var r in _relations) sb.AppendLine($"  {SafeId(r.FromTable)} --> {SafeId(r.ToTable)} : {r.FromCol}");
        }
        else if (_mode == "bpmn")
        {
            sb.AppendLine("flowchart LR");
            foreach (var t in _tables) sb.AppendLine($"  {SafeId(t.Name)}[\"{t.Name} ({t.Columns.Count} kolom)\"]");
            foreach (var r in _relations) sb.AppendLine($"  {SafeId(r.ToTable)} -->|{r.FromCol}| {SafeId(r.FromTable)}");
        }
        else
        {
            sb.AppendLine("erDiagram");
            foreach (var t in _tables)
            {
                sb.AppendLine($"  {SafeId(t.Name)} {{");
                foreach (var c in t.Columns)
                {
                    var key = c.IsPk ? " PK" : c.IsFk ? " FK" : "";
                    sb.AppendLine($"    {SafeType(c.Type)} {SafeId(c.Name)}{key}");
                }
                sb.AppendLine("  }");
            }
            foreach (var r in _relations) sb.AppendLine($"  {SafeId(r.ToTable)} ||--o{{ {SafeId(r.FromTable)} : \"{r.FromCol}\"");
        }
        return sb.ToString();
    }

    private static string SafeId(string s) => new(s.Select(ch => char.IsLetterOrDigit(ch) || ch == '_' ? ch : '_').ToArray());
    private static string SafeType(string s) => SafeId(s.Split('(')[0].Trim());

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
let dragNode = null, panStart = null;

function applyVp() { vp.setAttribute('transform', `translate(${state.tx},${state.ty}) scale(${state.s})`); }
window.diagramZoom = (f) => { state.s = Math.max(0.2, Math.min(3, state.s * f)); applyVp(); };
window.diagramFit = () => {
  if (!state.nodes.length) return;
  const maxX = Math.max(...state.nodes.map(n => n.x + n.w)) + 40;
  const maxY = Math.max(...state.nodes.map(n => n.y + n.h)) + 40;
  const vw = svg.clientWidth || 900, vh = svg.clientHeight || 600;
  state.s = Math.min(1.1, Math.max(0.25, Math.min(vw / maxX, vh / maxY)));
  state.tx = Math.max(20, (vw - maxX * state.s) / 2);
  state.ty = Math.max(20, (vh - maxY * state.s) / 2);
  applyVp();
};

function esc(s) { return String(s||'').replace(/[&<>"]/g, m => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[m])); }

function layout(data) {
  const mode = data.mode || 'erd';
  const colW = mode === 'compact' ? 210 : 250;
  const gapX = mode === 'bpmn' ? 90 : 54, gapY = 44;
  const perRow = Math.max(2, Math.ceil(Math.sqrt(data.tables.length)));
  // Untuk mode BPMN/Alur: urutkan tabel induk (target FK) di kiri, tabel anak di kanan
  const tables = [...data.tables];
  if (mode === 'bpmn') {
    const inDeg = {}; tables.forEach(t => inDeg[t.name] = 0);
    data.relations.forEach(r => { if (inDeg[r.from] !== undefined) inDeg[r.from]++; });
    tables.sort((a, b) => (inDeg[a.name]||0) - (inDeg[b.name]||0));
  }
  const nodes = [];
  let rowY = 20, rowMaxH = 0;
  tables.forEach((t, i) => {
    const col = i % perRow;
    if (col === 0 && i > 0) { rowY += rowMaxH + gapY; rowMaxH = 0; }
    const shownCols = mode === 'compact' ? t.cols.slice(0, 6) : mode === 'bpmn' ? t.cols.filter(c => c.pk || c.fk).slice(0, 6) : t.cols;
    const headH = mode === 'uml' ? 44 : 34;
    const h = headH + Math.max(1, shownCols.length) * 22 + (shownCols.length < t.cols.length ? 20 : 10);
    rowMaxH = Math.max(rowMaxH, h);
    nodes.push({ name: t.name, isView: t.isView, cols: t.cols, shownCols, x: 20 + col * (colW + gapX), y: rowY, w: colW, h, headH });
  });
  return nodes;
}

function draw() {
  const dark = state.dark;
  document.body.style.background = dark ? '#0d1117' : '#f8fafc';
  const cardBg = dark ? '#161b22' : '#ffffff';
  const cardStroke = dark ? '#30363d' : '#cbd5e1';
  const headBg = state.mode === 'uml' ? (dark ? '#1f2937' : '#e0e7ff') : state.mode === 'bpmn' ? (dark ? '#0f2942' : '#dbeafe') : (dark ? '#1c2433' : '#f1f5f9');
  const txt = dark ? '#e6edf3' : '#0f172a';
  const txt2 = dark ? '#8b949e' : '#475569';
  const byName = Object.fromEntries(state.nodes.map(n => [n.name, n]));

  let html = '';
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

  // Tabel / Entity / Class / Activity
  for (const n of state.nodes) {
    const rx = state.mode === 'bpmn' ? 14 : state.mode === 'uml' ? 2 : 9;
    const accent = n.isView ? '#a855f7' : state.mode === 'uml' ? '#6366f1' : state.mode === 'bpmn' ? '#0ea5e9' : '#14b8a6';
    html += `<g class="node" data-name="${esc(n.name)}" transform="translate(${n.x},${n.y})" style="cursor:move">`;
    html += `<rect width="${n.w}" height="${n.h}" rx="${rx}" fill="${cardBg}" stroke="${cardStroke}" stroke-width="1.2"/>`;
    html += `<rect width="${n.w}" height="${n.headH}" rx="${rx}" fill="${headBg}"/>`;
    html += `<rect y="${n.headH - 6}" width="${n.w}" height="6" fill="${headBg}"/>`;
    html += `<rect width="4" height="${n.headH}" rx="2" fill="${accent}"/>`;
    if (state.mode === 'uml') {
      html += `<text x="${n.w/2}" y="15" font-size="9.5" fill="${txt2}" text-anchor="middle">&lt;&lt;${n.isView ? 'view' : 'entity'}&gt;&gt;</text>`;
      html += `<text x="${n.w/2}" y="33" font-size="13" font-weight="700" fill="${txt}" text-anchor="middle">${esc(n.name)}</text>`;
    } else {
      html += `<text x="14" y="22" font-size="13" font-weight="700" fill="${txt}">${esc(n.name)}</text>`;
      html += `<text x="${n.w - 10}" y="21" font-size="10" fill="${txt2}" text-anchor="end">${n.cols.length} kol</text>`;
    }
    html += `<line x1="0" y1="${n.headH}" x2="${n.w}" y2="${n.headH}" stroke="${cardStroke}" stroke-width="1"/>`;
    let y = n.headH + 17;
    for (const c of n.shownCols) {
      const badge = c.pk ? 'PK' : c.fk ? 'FK' : '';
      const bColor = c.pk ? '#f59e0b' : '#38bdf8';
      if (badge) html += `<text x="10" y="${y}" font-size="9.5" font-weight="700" fill="${bColor}">${badge}</text>`;
      const nameX = badge ? 30 : 12;
      const prefix = state.mode === 'uml' ? '+ ' : '';
      html += `<text x="${nameX}" y="${y}" font-size="11.5" fill="${txt}">${esc(prefix + c.name)}</text>`;
      html += `<text x="${n.w - 10}" y="${y}" font-size="10.5" fill="${txt2}" text-anchor="end" font-family="Consolas,monospace">${esc(c.type.slice(0, 16))}</text>`;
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
  if (sameDb) state.nodes.forEach(n => { if (prevPos[n.name]) { n.x = prevPos[n.name].x; n.y = prevPos[n.name].y; } });
  draw();
  if (!sameDb) window.diagramFit();
};

function buildStandaloneSvg() {
  const maxX = Math.max(400, ...state.nodes.map(n => n.x + n.w)) + 40;
  const maxY = Math.max(300, ...state.nodes.map(n => n.y + n.h)) + 40;
  const bg = state.dark ? '#0d1117' : '#ffffff';
  const defs = svg.querySelector('defs').outerHTML;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${maxX}" height="${maxY}" viewBox="0 0 ${maxX} ${maxY}" style="font-family:Segoe UI,system-ui,sans-serif">${defs}<rect width="100%" height="100%" fill="${bg}"/><g>${vp.innerHTML}</g></svg>`;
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

svg.addEventListener('pointerdown', (e) => {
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
    dragNode.n.x = dragNode.sx + (e.clientX - dragNode.ox) / state.s;
    dragNode.n.y = dragNode.sy + (e.clientY - dragNode.oy) / state.s;
    draw();
  } else if (panStart) {
    state.tx = panStart.tx + (e.clientX - panStart.ox);
    state.ty = panStart.ty + (e.clientY - panStart.oy);
    applyVp();
  }
});
window.addEventListener('pointerup', () => { dragNode = null; panStart = null; });
</script>
</body>
</html>
""";
}
