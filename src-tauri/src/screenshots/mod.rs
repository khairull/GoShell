//! Skrinsut terenkripsi (docs/RENCANA-SKRINSUT.md di branch `windows`, tahap 4 Linux). Penangkapan dari webview
//! sendiri (`snap.rs`), berkas `.gsshot` dari core (`goshell_core::shot`), galeri, samarkan/potong (dikerjakan
//! UI di kanvas lalu disimpan sebagai salinan baru), pengaturan & pembersihan, dan laporan (`report.rs`).
//!
//! Waktu (`waktu` ISO-8601 dengan offset dan cap `yyyyMMdd-HHmmss`) diberikan UI dari jam lokal, karena aplikasi
//! tidak memakai pustaka zona waktu; keduanya divalidasi di sini.

pub mod report;
pub mod snap;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use base64::Engine;
use goshell_core::{ShotData, ShotMeta, ai::redact::redact_secrets};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::state::{ApiError, ApiResult, Runtime, Workspace};
use report::{ReportItem, ReportKind};
use snap::SnapRect;

const SETTINGS: &str = "screenshots";
const MAX_LIST: usize = 5000;
const MAX_TEXT: usize = 64 * 1024;
const MAX_NOTE: usize = 1000;
pub const MAX_REPORT: usize = 50;

pub fn dir(state: &Runtime) -> PathBuf {
    state.data_dir.join("screenshots")
}

/// Pengaturan lokal (sama dengan `shots.*` Windows).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShotSettings {
    /// Masa simpan (hari); 0 = selamanya.
    pub retention_days: u32,
    /// Batas total folder skrinsut (MB); 0 = tanpa batas.
    pub max_total_mb: u64,
    /// Salin otomatis ke clipboard setiap mengambil skrinsut.
    pub auto_copy: bool,
    /// Folder induk laporan; kosong = `~/Documents/GoShell/Laporan` (folder Dokumen XDG).
    pub report_dir: Option<String>,
}

impl Default for ShotSettings {
    fn default() -> Self {
        Self {
            retention_days: 90,
            max_total_mb: 1024,
            auto_copy: false,
            report_dir: None,
        }
    }
}

pub fn settings(state: &Runtime) -> ShotSettings {
    crate::config::load(&state.data_dir, SETTINGS).unwrap_or_default()
}

// ---------------------------------------------------------------- validasi & bantuan

/// `2026-12-14T10:15:00.123+08:00` (tanpa pustaka zona waktu: cukup bentuknya).
fn time_valid(t: &str) -> bool {
    let b = t.as_bytes();
    t.len() >= 25
        && t.len() <= 40
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && t.is_ascii()
        && !t.chars().any(|c| c.is_whitespace())
        && t[t.len() - 6..].starts_with(['+', '-'])
        && t.as_bytes()[t.len() - 3] == b':'
}

fn clip(s: Option<String>, max: usize) -> Option<String> {
    let s = s?.trim().to_string();
    if s.is_empty() {
        return None;
    }
    Some(if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s[..cut].to_string()
    } else {
        s
    })
}

/// Lebar × tinggi dari header PNG (IHDR).
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

fn shot_path(state: &Runtime, id: &str) -> ApiResult<PathBuf> {
    goshell_core::shot_path(&dir(state), id)
        .ok_or_else(|| ApiError::new("invalid", "Id skrinsut tidak valid"))
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn id_of(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Metadata untuk UI/agen: tanpa teks terminal (ditandai `adaTeks`).
fn meta_view(id: &str, m: &ShotMeta, bytes: Option<u64>) -> Value {
    let mut light = m.clone();
    let has_text = light.text.take().is_some_and(|t| !t.is_empty());
    json!({ "id": id, "meta": light, "adaTeks": has_text, "bytes": bytes })
}

/// Hapus berkas lama sesuai pengaturan (umur & batas total).
pub fn cleanup(state: &Runtime) -> usize {
    let s = settings(state);
    let files = goshell_core::shot_list(&dir(state));
    let gone = goshell_core::shot_expired(
        &files,
        s.retention_days,
        s.max_total_mb * 1024 * 1024,
        goshell_core::now_ms(),
    );
    let mut n = 0;
    for p in gone {
        if std::fs::remove_file(&p).is_ok() {
            n += 1;
        }
    }
    if n > 0
        && let Ok(w) = state.work()
    {
        w.vault.audit(
            "screenshot.cleanup".into(),
            format!("{n} berkas"),
            String::new(),
            true,
        );
    }
    n
}

/// Data yang menyertai potret (dari UI).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureReq {
    /// "tampilan" | "jendela" | "terminal".
    pub source: String,
    pub rect: Option<SnapRect>,
    pub menu: String,
    pub server: Option<String>,
    pub tab: Option<String>,
    /// Teks layar terminal yang terlihat (disaring di sini).
    pub text: Option<String>,
    pub note: Option<String>,
    /// ISO-8601 lokal dengan offset.
    pub time: String,
    /// `yyyyMMdd-HHmmss` lokal.
    pub stamp: String,
}

pub struct Taken {
    pub id: String,
    pub meta: ShotMeta,
    pub png: Vec<u8>,
}

/// Potret webview, enkripsi, simpan. Dipakai tombol kamera dan alat agen `skrinsut_terminal`.
pub async fn capture(
    state: &Runtime,
    window: &WebviewWindow,
    req: CaptureReq,
    agent: Option<String>,
) -> ApiResult<Taken> {
    let w = state.work()?;
    if !matches!(req.source.as_str(), "tampilan" | "jendela" | "terminal") {
        return Err(ApiError::new("invalid", "Sumber skrinsut tidak dikenal"));
    }
    if !time_valid(&req.time) || !goshell_core::shot_id_valid(&req.stamp) || req.stamp.len() != 15 {
        return Err(ApiError::new("invalid", "Waktu skrinsut tidak valid"));
    }
    let png = snap::snapshot_webview(window, req.rect)
        .await
        .map_err(|e| ApiError::new("screenshot", e))?;
    let (width, height) =
        png_size(&png).ok_or_else(|| ApiError::new("screenshot", "Gambar skrinsut tidak valid"))?;
    let text = if req.source == "terminal" {
        clip(req.text, MAX_TEXT).map(|t| redact_secrets(&t))
    } else {
        None
    };
    let meta = ShotMeta {
        v: 1,
        time: req.time,
        menu: clip(Some(req.menu), 100).unwrap_or_else(|| "GoShell".into()),
        source: req.source,
        server: clip(req.server, 200),
        tab: clip(req.tab, 200),
        note: clip(req.note, MAX_NOTE),
        width,
        height,
        text,
        origin: None,
        redacted: false,
        agent: agent.clone(),
    };
    let base = dir(state);
    let stamp = req.stamp.clone();
    let (vault, m2, png2) = (w.vault.clone(), meta.clone(), png.clone());
    let path = tokio::task::spawn_blocking(move || {
        let p = goshell_core::shot_new_path(&base, &stamp)?;
        vault.shot_write(path_str(&p), m2, png2)?;
        Ok::<_, goshell_core::CoreError>(p)
    })
    .await
    .map_err(|_| ApiError::new("task", "Skrinsut gagal disimpan"))?
    .map_err(|e| w.error(e))?;
    let id = id_of(&path);
    let detail = match &agent {
        Some(a) => format!("{} · {} · diambil {a}", meta.menu, meta.source),
        None => format!("{} · {}", meta.menu, meta.source),
    };
    w.vault
        .audit("screenshot.take".into(), id.clone(), detail, true);
    cleanup(state);
    Ok(Taken { id, meta, png })
}

pub fn read(w: &Workspace, state: &Runtime, id: &str) -> ApiResult<ShotData> {
    let p = shot_path(state, id)?;
    if !p.is_file() {
        return Err(ApiError::new("not_found", "Skrinsut tidak ditemukan"));
    }
    w.vault.shot_read(path_str(&p)).map_err(|e| w.error(e))
}

/// Semua skrinsut (terbaru dulu) dengan metadata; berkas yang tidak terbuka dilewati.
pub fn list_all(w: &Workspace, state: &Runtime) -> Vec<(String, ShotMeta, u64)> {
    let mut files = goshell_core::shot_list(&dir(state));
    files.sort_by_key(|f| std::cmp::Reverse(id_of(&f.0)));
    files
        .into_iter()
        .take(MAX_LIST)
        .filter_map(|(p, size, _)| {
            let m = w.vault.shot_read_meta(path_str(&p)).ok()?;
            Some((id_of(&p), m, size))
        })
        .collect()
}

// ---------------------------------------------------------------- perintah IPC

#[tauri::command]
pub async fn shot_capture(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, Runtime>,
    req: CaptureReq,
) -> ApiResult<Value> {
    let t = capture(&state, &window, req, None).await?;
    let copied = if settings(&state).auto_copy {
        snap::copy_png(&app, t.png).await.is_ok()
    } else {
        false
    };
    let mut v = meta_view(&t.id, &t.meta, None);
    v["copied"] = json!(copied);
    Ok(v)
}

#[tauri::command]
pub async fn shots_list(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    let w = state.work()?;
    let rt = state.inner();
    // Runtime bukan 'static di sini; baca langsung (berkas kecil, hanya blok metadata yang didekripsi)
    let rows = list_all(&w, rt);
    Ok(rows
        .iter()
        .map(|(id, m, b)| meta_view(id, m, Some(*b)))
        .collect())
}

#[tauri::command]
pub async fn shot_open(state: State<'_, Runtime>, id: String) -> ApiResult<Value> {
    let w = state.work()?;
    let d = read(&w, &state, &id)?;
    Ok(json!({
        "id": id,
        "meta": d.meta,
        "png": base64::engine::general_purpose::STANDARD.encode(&d.png),
    }))
}

#[tauri::command]
pub async fn shot_note(
    state: State<'_, Runtime>,
    id: String,
    note: Option<String>,
) -> ApiResult<()> {
    let w = state.work()?;
    let p = shot_path(&state, &id)?;
    let mut m = w
        .vault
        .shot_read_meta(path_str(&p))
        .map_err(|e| w.error(e))?;
    m.note = clip(note, MAX_NOTE);
    w.vault
        .shot_update_meta(path_str(&p), m)
        .map_err(|e| w.error(e))
}

#[tauri::command]
pub async fn shot_delete(state: State<'_, Runtime>, ids: Vec<String>) -> ApiResult<usize> {
    let w = state.work()?;
    let mut n = 0;
    for id in ids.iter().take(MAX_LIST) {
        let p = shot_path(&state, id)?;
        if std::fs::remove_file(&p).is_ok() {
            n += 1;
            w.vault
                .audit("screenshot.delete".into(), id.clone(), String::new(), true);
        }
    }
    Ok(n)
}

#[tauri::command]
pub async fn shot_copy(app: AppHandle, state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let d = read(&w, &state, &id)?;
    snap::copy_png(&app, d.png)
        .await
        .map_err(|e| ApiError::new("clipboard", e))
}

#[tauri::command]
pub async fn shot_export(state: State<'_, Runtime>, id: String) -> ApiResult<bool> {
    let w = state.work()?;
    let d = read(&w, &state, &id)?;
    let Some(out) = rfd::AsyncFileDialog::new()
        .set_title("Ekspor skrinsut sebagai PNG tanpa enkripsi")
        .set_file_name(format!(
            "{}.png",
            goshell_core::shot_export_name(&id, &d.meta)
        ))
        .add_filter("PNG", &["png"])
        .save_file()
        .await
    else {
        return Ok(false);
    };
    w.check()?;
    let chosen = out.path().to_path_buf();
    let parent = std::fs::canonicalize(
        chosen
            .parent()
            .ok_or_else(|| ApiError::new("invalid", "Folder tujuan tidak valid"))?,
    )?;
    if parent.starts_with(std::fs::canonicalize(&state.data_dir)?) {
        return Err(ApiError::new(
            "invalid",
            "Pilih lokasi di luar data aplikasi",
        ));
    }
    let name = chosen
        .file_name()
        .ok_or_else(|| ApiError::new("invalid", "Nama berkas tidak valid"))?;
    std::fs::write(parent.join(name), &d.png)?;
    w.vault.audit(
        "screenshot.export".into(),
        id,
        path_str(&parent.join(name)),
        true,
    );
    Ok(true)
}

/// Salinan hasil samarkan/potong (PNG dari kanvas UI). Selalu berkas baru terenkripsi; teks terminal asal hanya
/// ikut bila `keepText`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditReq {
    pub id: String,
    pub png: String,
    pub redacted: bool,
    pub keep_text: bool,
    pub delete_original: bool,
    pub time: String,
    pub stamp: String,
}

#[tauri::command]
pub async fn shot_save_edit(state: State<'_, Runtime>, req: EditReq) -> ApiResult<Value> {
    let w = state.work()?;
    if !time_valid(&req.time) || !goshell_core::shot_id_valid(&req.stamp) || req.stamp.len() != 15 {
        return Err(ApiError::new("invalid", "Waktu skrinsut tidak valid"));
    }
    let png = base64::engine::general_purpose::STANDARD
        .decode(req.png.as_bytes())
        .map_err(|_| ApiError::new("invalid", "Gambar tidak valid"))?;
    let (width, height) =
        png_size(&png).ok_or_else(|| ApiError::new("invalid", "Gambar tidak valid"))?;
    let old = read(&w, &state, &req.id)?;
    let mut m = old.meta.clone();
    m.time = req.time;
    m.width = width;
    m.height = height;
    m.origin = Some(req.id.clone());
    m.redacted = m.redacted || req.redacted;
    if !req.keep_text {
        m.text = None;
    }
    let p = goshell_core::shot_new_path(&dir(&state), &req.stamp).map_err(|e| w.error(e))?;
    w.vault
        .shot_write(path_str(&p), m.clone(), png)
        .map_err(|e| w.error(e))?;
    let id = id_of(&p);
    w.vault.audit(
        "screenshot.redact".into(),
        id.clone(),
        format!(
            "salinan dari {}{}",
            req.id,
            if req.redacted { " · disamarkan" } else { "" }
        ),
        true,
    );
    if req.delete_original {
        let op = shot_path(&state, &req.id)?;
        if std::fs::remove_file(&op).is_ok() {
            w.vault.audit(
                "screenshot.delete".into(),
                req.id.clone(),
                "diganti salinan".into(),
                true,
            );
        }
    }
    Ok(meta_view(&id, &m, None))
}

#[tauri::command]
pub fn shot_settings(state: State<'_, Runtime>) -> ApiResult<Value> {
    let s = settings(&state);
    Ok(json!({
        "settings": s,
        "reportRoot": path_str(&report_root(&s)),
        "defaultRoot": path_str(&default_report_root()),
    }))
}

#[tauri::command]
pub fn shot_settings_save(state: State<'_, Runtime>, settings: ShotSettings) -> ApiResult<()> {
    state.work()?;
    let mut s = settings;
    s.retention_days = s.retention_days.min(3650);
    s.max_total_mb = s.max_total_mb.min(1024 * 1024);
    s.report_dir = s.report_dir.filter(|d| !d.trim().is_empty());
    if let Some(d) = &s.report_dir
        && !Path::new(d).is_absolute()
    {
        return Err(ApiError::new(
            "invalid",
            "Folder laporan harus path absolut",
        ));
    }
    crate::config::save(&state.data_dir, SETTINGS, &s)?;
    cleanup(&state);
    Ok(())
}

// ---------------------------------------------------------------- laporan

/// Folder Dokumen pengguna (XDG `DOCUMENTS`, mis. `~/Dokumen`), cadangan `~/Documents`.
fn documents_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    if let Ok(out) = std::process::Command::new("xdg-user-dir")
        .arg("DOCUMENTS")
        .output()
    {
        let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if out.status.success() && p.is_absolute() && p != home {
            return p;
        }
    }
    home.join("Documents")
}

fn default_report_root() -> PathBuf {
    documents_dir().join("GoShell").join("Laporan")
}

pub fn report_root(s: &ShotSettings) -> PathBuf {
    match &s.report_dir {
        Some(d) => PathBuf::from(d),
        None => default_report_root(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportReq {
    pub ids: Vec<String>,
    pub kind: String,
    pub title: String,
    pub note: Option<String>,
    /// `null` = laporan sederhana; selain itu id agen (`claude`/`codex`/`antigravity`).
    pub agent: Option<String>,
    /// Tanggal lokal `yyyy-MM-dd`.
    pub date: String,
    /// Waktu lokal `yyyy-MM-dd HH:mm`.
    pub created: String,
}

/// Prompt awal + folder tambahan untuk tab agen berikutnya (dipakai sekali oleh `launch_agent`).
#[derive(Debug, Clone)]
pub struct AgentStart {
    pub agent: String,
    pub prompt: String,
    pub add_dirs: Vec<PathBuf>,
}

pub fn pending_start() -> &'static Mutex<Option<(AgentStart, std::time::Instant)>> {
    static P: OnceLock<Mutex<Option<(AgentStart, std::time::Instant)>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(None))
}

/// Ambil prompt awal untuk agen ini bila disiapkan < 2 menit lalu.
pub fn take_start(agent: &str) -> Option<AgentStart> {
    let mut g = pending_start().lock().unwrap();
    match g.as_ref() {
        Some((s, at)) if s.agent == agent && at.elapsed() < Duration::from_secs(120) => {
            g.take().map(|x| x.0)
        }
        _ => None,
    }
}

/// Nama tampilan agen yang bisa membuat laporan (sama dengan katalog Agen AI).
fn agent_label(agent: &str) -> Option<&'static str> {
    match agent {
        "claude" => Some("Claude Code"),
        "codex" => Some("Codex"),
        "antigravity" => Some("Antigravity"),
        _ => None,
    }
}

fn unique_dir(root: &Path, name: &str) -> PathBuf {
    let mut p = root.join(name);
    let mut i = 2;
    while p.exists() {
        p = root.join(format!("{name}-{i}"));
        i += 1;
    }
    p
}

#[tauri::command]
pub async fn report_create(state: State<'_, Runtime>, req: ReportReq) -> ApiResult<Value> {
    let w = state.work()?;
    let title = clip(Some(req.title.clone()), 200)
        .ok_or_else(|| ApiError::new("invalid", "Judul laporan wajib diisi"))?;
    if req.ids.is_empty() || req.ids.len() > MAX_REPORT {
        return Err(ApiError::new(
            "invalid",
            format!("Pilih 1–{MAX_REPORT} skrinsut"),
        ));
    }
    let valid_date = req.date.len() == 10
        && req.date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !valid_date || req.created.len() > 20 {
        return Err(ApiError::new("invalid", "Tanggal laporan tidak valid"));
    }
    if let Some(a) = &req.agent
        && agent_label(a).is_none()
    {
        return Err(ApiError::new("invalid", "Agen tidak dikenal"));
    }
    let kind = ReportKind::parse(&req.kind);
    let note = clip(req.note.clone(), 4000);
    // Urut waktu (id = cap waktu)
    let mut ids = req.ids.clone();
    ids.sort();
    ids.dedup();
    let mut items = Vec::new();
    let mut pngs = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let d = read(&w, &state, id)?;
        items.push(ReportItem {
            id: id.clone(),
            file: report::image_file(i, id),
            meta: d.meta,
        });
        pngs.push(d.png);
    }
    let root = report_root(&settings(&state));
    std::fs::create_dir_all(&root)?;
    let folder = unique_dir(&root, &report::folder_name(&req.date, &title));
    std::fs::create_dir_all(folder.join("gambar"))?;
    for (it, png) in items.iter().zip(&pngs) {
        std::fs::write(folder.join(&it.file), png)?;
    }
    std::fs::write(
        folder.join(report::MATERIALS_FILE),
        report::materials(&title, kind, note.as_deref(), &items),
    )?;
    let folder_s = path_str(&folder);
    let agent_label = req.agent.as_deref().and_then(agent_label);
    match &req.agent {
        None => {
            std::fs::write(
                folder.join("laporan.md"),
                report::simple_markdown(&title, kind, note.as_deref(), &req.created, &items),
            )?;
            std::fs::write(
                folder.join("laporan.html"),
                report::simple_html(&title, kind, note.as_deref(), &req.created, &items),
            )?;
        }
        Some(agent) => {
            let work = state.data_dir.join("agent").join(agent);
            std::fs::create_dir_all(&work)?;
            std::fs::write(
                work.join(report::TASK_FILE),
                report::agent_task(&title, kind, note.as_deref(), &folder_s, &items),
            )?;
            *pending_start().lock().unwrap() = Some((
                AgentStart {
                    agent: agent.clone(),
                    prompt: report::AGENT_PROMPT.into(),
                    add_dirs: vec![folder.clone()],
                },
                std::time::Instant::now(),
            ));
        }
    }
    w.vault.audit(
        "report.create".into(),
        title,
        format!(
            "{} · {} gambar · {} · {folder_s}",
            kind.label(),
            items.len(),
            agent_label.unwrap_or("laporan sederhana")
        ),
        true,
    );
    Ok(json!({ "folder": folder_s }))
}

/// Buka folder laporan di pengelola berkas (hanya di bawah folder laporan).
#[tauri::command]
pub fn report_open_folder(state: State<'_, Runtime>, folder: String) -> ApiResult<()> {
    let root = std::fs::canonicalize(report_root(&settings(&state)))?;
    let target = std::fs::canonicalize(&folder)?;
    if !target.starts_with(&root) || !target.is_dir() {
        return Err(ApiError::new(
            "invalid",
            "Folder bukan folder laporan GoShell",
        ));
    }
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(&target).spawn()?;
    Ok(())
}

// ---------------------------------------------------------------- skrinsut terminal oleh agen

type AgentReply = tokio::sync::oneshot::Sender<Result<CaptureReq, String>>;

fn agent_waiting() -> &'static Mutex<HashMap<String, AgentReply>> {
    static W: OnceLock<Mutex<HashMap<String, AgentReply>>> = OnceLock::new();
    W.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Potret tab terminal `sid` untuk agen: UI menampilkan tab itu, mengirim area + teks layar lewat
/// `shot_agent_reply`, lalu potret disimpan di galeri (ditandai nama agen).
pub async fn agent_capture(
    app: &AppHandle,
    sid: &str,
    agent_label: &str,
    note: Option<String>,
) -> Result<Taken, String> {
    let req_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = tokio::sync::oneshot::channel();
    agent_waiting().lock().unwrap().insert(req_id.clone(), tx);
    let _ = app.emit(
        "shot-agent-request",
        json!({ "requestId": req_id, "sessionId": sid }),
    );
    let res = tokio::time::timeout(Duration::from_secs(15), rx).await;
    agent_waiting().lock().unwrap().remove(&req_id);
    let mut req = match res {
        Ok(Ok(Ok(r))) => r,
        Ok(Ok(Err(e))) => return Err(e),
        _ => return Err("Tab tidak bisa ditampilkan untuk dipotret (batas waktu).".into()),
    };
    req.source = "terminal".into();
    req.note = note;
    let window = app
        .get_webview_window("main")
        .or_else(|| app.webview_windows().into_values().next())
        .ok_or("Jendela GoShell tidak ditemukan")?;
    let state = app.state::<Runtime>();
    capture(&state, &window, req, Some(agent_label.to_string()))
        .await
        .map_err(|e| e.message)
}

#[tauri::command]
pub fn shot_agent_reply(
    request_id: String,
    req: Option<CaptureReq>,
    error: Option<String>,
) -> ApiResult<()> {
    if let Some(tx) = agent_waiting().lock().unwrap().remove(&request_id) {
        let _ = tx.send(req.ok_or_else(|| error.unwrap_or_else(|| "Tab tidak tersedia".into())));
    }
    Ok(())
}

/// Folder PNG skrinsut milik satu agen: `<data>/agent/<agen>/skrinsut/<token8>` (dihapus saat agen berhenti).
pub fn agent_shot_dir(data_dir: &Path, agent: &str, token: &str) -> PathBuf {
    data_dir
        .join("agent")
        .join(agent)
        .join("skrinsut")
        .join(&token[..8.min(token.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validasi_waktu_ukuran_png_dan_potong_teks() {
        assert!(time_valid("2026-12-14T10:15:00.123+08:00"));
        assert!(!time_valid("2026-12-14T10:15:00.123Z"));
        assert!(!time_valid("2026-12-14 10:15:00.123+08:00"));
        assert!(!time_valid("kemarin"));
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1280u32.to_be_bytes());
        png.extend_from_slice(&720u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1280, 720)));
        assert_eq!(png_size(b"GIF89a"), None);
        assert_eq!(clip(Some("  ".into()), 10), None);
        assert_eq!(clip(Some("ééé".into()), 3).as_deref(), Some("é"));
        let d = agent_shot_dir(Path::new("/d"), "claude", "abcdef0123456789");
        assert_eq!(d, Path::new("/d/agent/claude/skrinsut/abcdef01"));
    }

    #[test]
    fn prompt_awal_agen_sekali_pakai() {
        *pending_start().lock().unwrap() = Some((
            AgentStart {
                agent: "codex".into(),
                prompt: "p".into(),
                add_dirs: vec![],
            },
            std::time::Instant::now(),
        ));
        assert!(take_start("claude").is_none());
        assert_eq!(take_start("codex").unwrap().prompt, "p");
        assert!(take_start("codex").is_none());
    }
}
