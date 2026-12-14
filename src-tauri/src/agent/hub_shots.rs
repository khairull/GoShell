//! AGEN-AI — alat MCP skrinsut (docs/RENCANA-SKRINSUT.md §4.1 di branch `windows`; padanan
//! `Agent/AgentHub.Shots.cs`). Agen hanya bisa membaca skrinsut yang diambil pengguna: metadata tanpa persetujuan,
//! gambar + teks terminal dengan persetujuan per panggilan. Agen hanya bisa memotret tab server miliknya sendiri.

use std::path::PathBuf;
use std::sync::Arc;

use goshell_core::ShotMeta;
use goshell_core::ai::redact::redact_secrets;
use goshell_core::ai::text as at;
use serde_json::{Value, json};

use super::bridge::AgentCtx;
use super::hub::{ApprovalRequest, Hub, int_arg, str_arg, tab_id};
use goshell_core::ai::policy::AgentClass;

pub const MAX_LIST: usize = 50;
pub const MAX_GET: usize = 20;

/// Satu skrinsut di galeri pengguna (metadata lengkap, termasuk teks).
#[derive(Debug, Clone)]
pub struct ShotRow {
    pub id: String,
    pub meta: ShotMeta,
}

/// Hasil potret tab oleh agen.
pub struct AgentShot {
    pub id: String,
    pub meta: ShotMeta,
    pub png: Vec<u8>,
}

/// Definisi alat untuk `tools/list` (bridge).
pub fn tools(
    tool: impl Fn(&str, &str, Value, &[&str]) -> Value,
    prop: impl Fn(&str, &str) -> Value,
) -> Vec<Value> {
    vec![
        tool(
            "daftar_skrinsut",
            "Daftar skrinsut yang diambil pengguna di GoShell (terbaru dulu): id, waktu, menu, sumber, label server, catatan, ada teks terminal. Hanya metadata, tanpa gambar.",
            json!({
                "sejak": prop("string", "Tanggal awal yyyy-MM-dd (opsional)"),
                "menu": prop("string", "Saring menu, mis. Terminal, Database, SFTP (opsional)"),
                "server": prop("string", "Saring label server (opsional)"),
                "maks": prop("integer", &format!("Jumlah maksimum (bawaan 20, maks {MAX_LIST})")),
            }),
            &[],
        ),
        tool(
            "ambil_skrinsut",
            &format!(
                "Ambil skrinsut (maks {MAX_GET} id) setelah pengguna menyetujui: GoShell menyimpan PNG di folder kerjamu dan mengembalikan path-nya, catatan, dan teks layar terminal (tersaring). Baca PNG dengan alat baca berkas/gambar milikmu."
            ),
            json!({
                "id": { "type": "array", "items": { "type": "string" }, "description": "Id dari daftar_skrinsut" },
                "alasan": prop("string", "Untuk apa gambar ini (ditampilkan ke pengguna), mis. 'laporan insiden web-01'"),
            }),
            &["id", "alasan"],
        ),
        tool(
            "skrinsut_terminal",
            "Potret layar tab server yang sedang kamu pakai (hanya tab milikmu, setelah pengguna menyetujui). Skrinsut tersimpan di galeri GoShell pengguna; kamu mendapat path PNG dan teks layar tersaring. Pakai untuk bukti di laporan, bukan untuk membaca output (pakai baca_layar).",
            json!({
                "tab_id": prop("string", "Tab server yang kamu pakai"),
                "alasan": prop("string", "Kenapa layar ini perlu dipotret (ditampilkan ke pengguna)"),
                "catatan": prop("string", "Keterangan gambar untuk galeri/laporan (opsional)"),
            }),
            &["tab_id", "alasan"],
        ),
    ]
}

/// `yyyy-MM-dd HH:mm:ss` dari `waktu` ISO-8601 lokal.
fn when(m: &ShotMeta) -> String {
    m.time
        .chars()
        .take(19)
        .collect::<String>()
        .replacen('T', " ", 1)
}

pub fn shot_line(r: &ShotRow) -> String {
    let m = &r.meta;
    let mut parts = vec![
        format!("id: {}", r.id),
        when(m),
        format!("menu: {}", m.menu),
        format!("sumber: {}", m.source),
    ];
    if let Some(s) = m.server.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("server: {s}"));
    }
    if let Some(n) = m.note.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("catatan: {}", at::clip(&at::visible(n), 300)));
    }
    parts.push(
        if m.text.as_deref().is_some_and(|t| !t.is_empty()) {
            "ada teks terminal"
        } else {
            "tanpa teks"
        }
        .into(),
    );
    parts.join(" · ")
}

fn text_block(t: &str) -> String {
    let (t, _) = at::for_agent(&redact_secrets(t), 300, 64 * 1024);
    format!("teks layar terminal (tersaring):\n```\n{t}\n```\n")
}

/// Saring daftar sesuai argumen `daftar_skrinsut` (pure, untuk tes).
pub fn filter_rows(mut rows: Vec<ShotRow>, args: &Value) -> Result<(Vec<ShotRow>, usize), String> {
    rows.sort_by(|a, b| b.meta.time.cmp(&a.meta.time));
    if let Some(since) = str_arg(args, "sejak") {
        let s = since.trim();
        let ok = s.len() == 10
            && s.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            });
        if !ok {
            return Err("Format 'sejak' harus yyyy-MM-dd.".into());
        }
        rows.retain(|r| r.meta.time.get(..10).is_some_and(|d| d >= s));
    }
    if let Some(menu) = str_arg(args, "menu") {
        let q = menu.to_lowercase();
        rows.retain(|r| r.meta.menu.to_lowercase().contains(&q));
    }
    if let Some(server) = str_arg(args, "server") {
        let q = server.to_lowercase();
        rows.retain(|r| {
            r.meta
                .server
                .as_deref()
                .unwrap_or("")
                .to_lowercase()
                .contains(&q)
        });
    }
    let max = int_arg(args, "maks")
        .unwrap_or(20)
        .clamp(1, MAX_LIST as i64) as usize;
    Ok((rows, max))
}

/// Id dari argumen `id` (larik atau teks dipisah koma/spasi), unik, urutan dipertahankan.
pub fn ids_arg(args: &Value) -> Vec<String> {
    let raw: Vec<String> = match args.get("id") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(Value::String(s)) => s.split([',', ' ']).map(str::to_string).collect(),
        _ => vec![],
    };
    let mut out: Vec<String> = Vec::new();
    for s in raw {
        let s = s.trim().to_string();
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

impl Hub {
    fn shot_folder(&self, ctx: &AgentCtx) -> PathBuf {
        self.term.agent_shot_dir(&ctx.agent, &ctx.token)
    }

    async fn ask_shots(
        &self,
        ctx: &AgentCtx,
        reason: &str,
        items: Vec<String>,
        title: Option<String>,
        warning: Option<String>,
    ) -> bool {
        let n = items.len();
        let req = ApprovalRequest {
            id: at::new_nonce(),
            agent: ctx.agent.clone(),
            agent_label: ctx.label.clone(),
            server: String::new(),
            command: String::new(),
            reason: at::visible(reason).trim().to_string(),
            class: AgentClass::Sensitive,
            class_label: AgentClass::Sensitive.label().into(),
            warning: Some(warning.unwrap_or_else(|| format!(
                "⚠ {n} gambar (beserta catatan dan teks terminal tersaring) akan disalin tanpa enkripsi ke folder kerja agen dan dikirim ke layanan AI agen (Anthropic / OpenAI / Google). Gambar tidak bisa disaring otomatis — pastikan tidak ada rahasia yang terlihat."
            ))),
            shots: Some(items.iter().map(|s| at::visible(s)).collect()),
            title: Some(title.unwrap_or_else(|| format!("{} meminta {n} skrinsut", ctx.label))),
        };
        self.term
            .flash(&format!("🤖 {} meminta skrinsut", ctx.label));
        self.approver.ask(req).await.is_some()
    }

    pub(super) async fn list_shots(&self, ctx: &Arc<AgentCtx>, args: &Value) -> (String, bool) {
        let rows = match self.term.shots() {
            Ok(r) => r,
            Err(e) => return (e, true),
        };
        let (rows, max) = match filter_rows(rows, args) {
            Ok(x) => x,
            Err(e) => return (e, true),
        };
        self.term.audit(
            "ai.screenshot.list",
            &ctx.label,
            &format!("{} dari {}", max.min(rows.len()), rows.len()),
            true,
        );
        if rows.is_empty() {
            return ("Tidak ada skrinsut yang cocok. Pengguna bisa mengambil skrinsut lewat ikon kamera GoShell (Ctrl+Shift+S).".into(), false);
        }
        let mut s = format!(
            "{} skrinsut cocok{}:\n",
            rows.len(),
            if rows.len() > max {
                format!(", ditampilkan {max} terbaru")
            } else {
                String::new()
            }
        );
        for r in rows.iter().take(max) {
            s.push_str(&format!("- {}\n", shot_line(r)));
        }
        s.push_str("Pakai ambil_skrinsut dengan id di atas untuk mendapatkan gambarnya (butuh persetujuan pengguna).");
        (s, false)
    }

    pub(super) async fn get_shots(&self, ctx: &Arc<AgentCtx>, args: &Value) -> (String, bool) {
        let ids = ids_arg(args);
        if ids.is_empty() {
            return (
                "Parameter 'id' kosong — ambil id dari daftar_skrinsut.".into(),
                true,
            );
        }
        if ids.len() > MAX_GET {
            return (format!("Maksimal {MAX_GET} skrinsut per panggilan."), true);
        }
        let reason = str_arg(args, "alasan").unwrap_or_default();
        let all = match self.term.shots() {
            Ok(r) => r,
            Err(e) => return (e, true),
        };
        let found: Vec<&ShotRow> = ids
            .iter()
            .filter_map(|id| all.iter().find(|r| r.id.eq_ignore_ascii_case(id)))
            .collect();
        let unknown: Vec<&str> = ids
            .iter()
            .filter(|id| !all.iter().any(|r| r.id.eq_ignore_ascii_case(id)))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            return (
                format!(
                    "Id tidak dikenal: {}. Pakai daftar_skrinsut.",
                    unknown.join(", ")
                ),
                true,
            );
        }
        let lines: Vec<String> = found.iter().map(|r| shot_line(r)).collect();
        if !self
            .ask_shots(ctx, &reason, lines.clone(), None, None)
            .await
        {
            self.term.audit(
                "ai.screenshot.read",
                &ctx.label,
                &format!("ditolak: {}", ids.join(", ")),
                false,
            );
            return (
                "Pengguna menolak memberikan skrinsut. Jangan meminta ulang tanpa bertanya dulu."
                    .into(),
                true,
            );
        }
        if ctx.is_revoked() {
            return ("Akses agen sudah dihentikan pengguna.".into(), true);
        }
        let dir = self.shot_folder(ctx);
        if let Err(e) = super::launcher::create_private_dir(&dir) {
            return (format!("Folder skrinsut agen tidak bisa dibuat: {e}"), true);
        }
        let mut s = format!(
            "{} skrinsut disimpan di folder kerjamu (PNG, tidak terenkripsi, dihapus saat tab agen ditutup):\n",
            found.len()
        );
        for (r, line) in found.iter().zip(&lines) {
            let (meta, png) = match self.term.shot_read(&r.id) {
                Ok(x) => x,
                Err(e) => return (e, true),
            };
            let path = dir.join(format!("{}.png", r.id));
            if let Err(e) = super::launcher::write_private(&path, &png) {
                return (format!("PNG tidak bisa ditulis: {e}"), true);
            }
            s.push_str(&format!(
                "\n## {}\npath: {}\n{line}\nukuran: {}×{}\n",
                r.id,
                path.display(),
                meta.width,
                meta.height
            ));
            if let Some(t) = meta.text.as_deref().filter(|t| !t.is_empty()) {
                s.push_str(&text_block(t));
            }
        }
        self.term
            .audit("ai.screenshot.read", &ctx.label, &ids.join(", "), true);
        (s.trim_end().to_string(), false)
    }

    pub(super) async fn terminal_shot(&self, ctx: &Arc<AgentCtx>, args: &Value) -> (String, bool) {
        let tid = str_arg(args, "tab_id").unwrap_or_default();
        let Some(sid) = self.find_tab(ctx, &tid) else {
            return (
                format!(
                    "Tab {tid} tidak dikenal atau bukan milik agen ini — hanya tab server yang kamu pakai yang bisa dipotret."
                ),
                true,
            );
        };
        if self.is_taken_over(&sid) {
            return (
                "Tab sedang diambil alih pengguna — tunggu sampai dikembalikan.".into(),
                true,
            );
        }
        let title = self.tab_title(&sid);
        let reason = str_arg(args, "alasan").unwrap_or_default();
        let note = str_arg(args, "catatan").map(|n| at::clip(&at::visible(&n), 1000));
        let mut label = format!("Tab {title} (tab_id {})", tab_id(&sid));
        if let Some(n) = &note {
            label.push_str(&format!(" · catatan: {}", at::clip(n, 200)));
        }
        let ok = self
            .ask_shots(
                ctx,
                &reason,
                vec![label],
                Some(format!("{} meminta memotret layar {title}", ctx.label)),
                Some("⚠ Layar tab ini akan dipotret dan disimpan di galeri skrinsut, lalu gambar + teks layar tersaring disalin tanpa enkripsi ke folder kerja agen dan dikirim ke layanan AI agen (Anthropic / OpenAI / Google). Pastikan tidak ada rahasia yang terlihat.".into()),
            )
            .await;
        if !ok {
            self.term.audit(
                "ai.screenshot.take",
                &ctx.label,
                &format!("ditolak: {title}"),
                false,
            );
            return (
                "Pengguna menolak memotret layar. Jangan meminta ulang tanpa bertanya dulu.".into(),
                true,
            );
        }
        if ctx.is_revoked() {
            return ("Akses agen sudah dihentikan pengguna.".into(), true);
        }
        if self.is_taken_over(&sid) {
            return (
                "Tab sedang diambil alih pengguna — tunggu sampai dikembalikan.".into(),
                true,
            );
        }
        let shot = match self.term.shot_take(&sid, &ctx.label, note).await {
            Ok(s) => s,
            Err(e) => return (format!("Layar tidak bisa dipotret: {e}"), true),
        };
        let dir = self.shot_folder(ctx);
        let path = dir.join(format!("{}.png", shot.id));
        if let Err(e) = super::launcher::create_private_dir(&dir)
            .and_then(|_| super::launcher::write_private(&path, &shot.png))
        {
            return (format!("PNG tidak bisa ditulis: {e}"), true);
        }
        self.term.audit(
            "ai.screenshot.take",
            &ctx.label,
            &format!("{} · {title}", shot.id),
            true,
        );
        let mut s = format!(
            "Skrinsut {} tersimpan di galeri pengguna.\npath: {}\nukuran: {}×{}\n",
            shot.id,
            path.display(),
            shot.meta.width,
            shot.meta.height
        );
        if let Some(t) = shot.meta.text.as_deref().filter(|t| !t.is_empty()) {
            s.push_str(&text_block(t));
        }
        (s.trim_end().to_string(), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, time: &str, menu: &str, server: Option<&str>) -> ShotRow {
        ShotRow {
            id: id.into(),
            meta: ShotMeta {
                v: 1,
                time: time.into(),
                menu: menu.into(),
                source: "tampilan".into(),
                server: server.map(Into::into),
                ..Default::default()
            },
        }
    }

    #[test]
    fn saring_daftar_dan_id() {
        let rows = vec![
            row(
                "20261201-080000",
                "2026-12-01T08:00:00.000+08:00",
                "Terminal",
                Some("web-01"),
            ),
            row(
                "20261214-101500",
                "2026-12-14T10:15:00.000+08:00",
                "Database",
                Some("db-01"),
            ),
            row(
                "20261210-090000",
                "2026-12-10T09:00:00.000+08:00",
                "Terminal",
                Some("WEB-02"),
            ),
        ];
        let (r, max) = filter_rows(rows.clone(), &json!({})).unwrap();
        assert_eq!(max, 20);
        assert_eq!(r[0].id, "20261214-101500");
        let (r, _) = filter_rows(
            rows.clone(),
            &json!({"sejak": "2026-12-10", "server": "web"}),
        )
        .unwrap();
        assert_eq!(
            r.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(),
            ["20261210-090000"]
        );
        let (r, _) = filter_rows(rows.clone(), &json!({"menu": "data"})).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(
            filter_rows(rows.clone(), &json!({"maks": 500})).unwrap().1,
            MAX_LIST
        );
        assert!(filter_rows(rows, &json!({"sejak": "10-12-2026"})).is_err());

        assert_eq!(ids_arg(&json!({"id": ["a", " b ", "a", ""]})), ["a", "b"]);
        assert_eq!(ids_arg(&json!({"id": "a, b c"})), ["a", "b", "c"]);
        assert!(ids_arg(&json!({})).is_empty());

        let mut r = row(
            "20261214-101500",
            "2026-12-14T10:15:00.000+08:00",
            "Terminal",
            Some("web-01"),
        );
        r.meta.text = Some("$ ls".into());
        r.meta.note = Some("cek\u{200b}".into());
        let line = shot_line(&r);
        assert_eq!(
            line,
            "id: 20261214-101500 · 2026-12-14 10:15:00 · menu: Terminal · sumber: tampilan · server: web-01 · catatan: cek · ada teks terminal",
            "{line}"
        );
    }
}
