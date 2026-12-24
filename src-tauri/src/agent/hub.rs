//! Hub agen AI: alat MCP (`daftar_server`, `jalankan`, `baca_layar`, `status_tab`), eksekusi perintah agen di tab
//! terminal server yang terlihat, persetujuan, ambil alih, Ctrl+C, kill switch, dan audit. Padanan
//! `Agent/AgentHub.cs` (Windows) — alur dan teks hasil untuk agen dibuat sama agar agen berperilaku sama di kedua
//! platform. Kebijakan & penyaring dari core (`goshell_core::ai`).
//!
//! Hub tidak mengenal Tauri: tab terminal, persetujuan, dan audit lewat trait [`Terminals`] & [`Approver`]
//! (implementasi aplikasi di `glue.rs`), sehingga seluruh alur bisa diuji dengan terminal tiruan.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use goshell_core::ai::policy::{self, AgentClass, AgentVerdict};
use goshell_core::ai::redact::redact_secrets;
use goshell_core::ai::text as at;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::watch;

use super::bridge::{AgentCtx, Bridge, ToolFuture, ToolHost};
use super::servers::{self, ServerEntry};
use super::stream::AgentStream;

pub type BoxFut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Server di vault, sebatas yang boleh dilihat agen (tanpa alamat/kredensial).
#[derive(Debug, Clone, Default)]
pub struct HostInfo {
    pub id: String,
    pub label: String,
    pub group: Option<String>,
    pub tags: Vec<String>,
    pub os: Option<String>,
    pub team: bool,
    /// Kunci isi salinan (`copies.rs`); sama = salinan identik (mis. host yang sama di dua team). Kosong = tidak digabung.
    pub copy_key: String,
    /// Sumber salinan: "Pribadi" atau nama team.
    pub source: String,
    /// Prioritas salinan utama (kecil = diutamakan), lalu `updated_at` terbaru.
    pub rank: i32,
    pub updated_at: i64,
}

/// Jembatan ke tab terminal & UI aplikasi.
pub trait Terminals: Send + Sync + 'static {
    fn hosts(&self) -> Vec<HostInfo>;
    /// Sesi terminal terbuka untuk host ini (milik siapa pun).
    fn open_sessions(&self, host_id: &str) -> Vec<String>;
    fn is_open(&self, sid: &str) -> bool;
    /// Minta UI membuka tab SSH baru untuk host dengan ID sesi `sid`, sebaiknya berdampingan dengan `beside`.
    fn open_tab(&self, host_id: &str, sid: &str, beside: Option<&str>);
    /// Ketik ke proses tab (seperti ketikan; ikut dilacak pengaman sudo).
    fn write(&self, sid: &str, data: Vec<u8>) -> BoxFut<Result<(), String>>;
    /// Teruskan byte ke layar tab di luar aliran output (gema tersembunyi yang dilepas).
    fn emit(&self, sid: &str, data: Vec<u8>);
    fn flash(&self, message: &str);
    fn changed(&self);
    fn audit(&self, kind: &str, target: &str, detail: &str, ok: bool);
    /// Skrinsut di galeri pengguna (metadata + teks). Bawaan: tidak tersedia (tes).
    fn shots(&self) -> Result<Vec<super::hub_shots::ShotRow>, String> {
        Err("Skrinsut tidak tersedia.".into())
    }
    /// Metadata + PNG satu skrinsut.
    fn shot_read(&self, _id: &str) -> Result<(goshell_core::ShotMeta, Vec<u8>), String> {
        Err("Skrinsut tidak tersedia.".into())
    }
    /// Tampilkan tab `sid`, potret, simpan di galeri (ditandai nama agen).
    fn shot_take(&self, _sid: &str, _agent_label: &str, _note: Option<String>) -> BoxFut<Result<super::hub_shots::AgentShot, String>> {
        Box::pin(async { Err("Skrinsut tidak tersedia.".into()) })
    }
    /// Folder PNG skrinsut milik satu agen (dihapus saat agen berhenti).
    fn agent_shot_dir(&self, agent: &str, token: &str) -> std::path::PathBuf {
        std::env::temp_dir().join("goshell-agent").join(agent).join("skrinsut").join(&token[..8.min(token.len())])
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub id: String,
    pub agent: String,
    pub agent_label: String,
    pub server: String,
    pub command: String,
    pub reason: String,
    pub class: AgentClass,
    pub class_label: String,
    /// Peringatan kebijakan untuk kelas berbahaya/sensitif/tidak pasti.
    pub warning: Option<String>,
    /// Permintaan skrinsut (bukan perintah): daftar gambar yang diminta; jawaban apa pun selain tolak = berikan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shots: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Dialog persetujuan. Hasil: perintah yang disetujui (mungkin diedit), atau None bila ditolak/kedaluwarsa.
pub trait Approver: Send + Sync + 'static {
    fn ask(&self, req: ApprovalRequest) -> BoxFut<Option<String>>;
}

/// Lama tunggu (skala 1.0 = nilai Windows; tes memakai skala kecil).
#[derive(Clone, Copy)]
pub struct Timing {
    pub scale: f64,
}

impl Timing {
    fn ms(&self, ms: u64) -> Duration {
        Duration::from_secs_f64(ms as f64 / 1000.0 * self.scale)
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

#[derive(Default)]
struct PendState {
    ended: Option<Instant>,
    exit: Option<i32>,
    output: Option<String>,
    truncated: bool,
    end_note: Option<String>,
}

struct Pending {
    nonce: String,
    command: String,
    verdict: AgentVerdict,
    server: String,
    /// Uji shell POSIX + lingkungan non-interaktif (bukan perintah agen: tanpa audit, tanpa hasil untuk agen).
    probe: bool,
    started: Instant,
    st: Mutex<PendState>,
    done: watch::Sender<bool>,
}

impl Pending {
    fn new(command: &str, verdict: AgentVerdict, server: &str, probe: bool) -> Arc<Self> {
        Arc::new(Self {
            nonce: at::new_nonce(),
            command: command.into(),
            verdict,
            server: server.into(),
            probe,
            started: Instant::now(),
            st: Mutex::new(PendState::default()),
            done: watch::channel(false).0,
        })
    }
    fn is_done(&self) -> bool {
        *self.done.borrow()
    }
    /// Akhiri tanpa hasil (dibatalkan) dengan catatan.
    fn cancel(&self, note: &str) {
        {
            let mut s = self.st.lock().unwrap();
            s.end_note = Some(note.into());
            s.ended.get_or_insert_with(Instant::now);
        }
        self.done.send_replace(true);
    }
    fn exit(&self) -> Option<i32> {
        self.st.lock().unwrap().exit
    }
}

struct TabState {
    owner: Arc<AgentCtx>,
    host_id: String,
    stream: AgentStream,
    got_data: bool,
    env_ready: bool,
    current: Option<Arc<Pending>>,
    last: Option<Arc<Pending>>,
    last_reported: bool,
    taken_over: bool,
}

impl TabState {
    fn new(owner: Arc<AgentCtx>, host_id: &str) -> Self {
        Self {
            owner,
            host_id: host_id.into(),
            stream: AgentStream::new(),
            got_data: false,
            env_ready: false,
            current: None,
            last: None,
            last_reported: false,
            taken_over: false,
        }
    }
}

struct AgentEntry {
    ctx: Arc<AgentCtx>,
    agent_tab: Option<String>,
    on_stop: Option<Box<dyn FnOnce() + Send>>,
}

pub struct Hub {
    me: Weak<Hub>,
    pub(super) term: Arc<dyn Terminals>,
    pub(super) approver: Arc<dyn Approver>,
    bridge: OnceLock<Weak<Bridge>>,
    tabs: Mutex<HashMap<String, TabState>>,
    agents: Mutex<HashMap<String, AgentEntry>>,
    /// Host yang ternyata tidak memakai shell POSIX (hasil uji shell) selama tab servernya ada.
    non_posix: Mutex<HashSet<String>>,
    timing: Timing,
}

/// ID tab pendek untuk agen: `t` + 6 heksa pertama ID sesi (sama dengan `AgentText.TabId` Windows).
pub fn tab_id(sid: &str) -> String {
    let hex: String = sid
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(6)
        .collect();
    format!("t{}", hex.to_lowercase())
}

pub(super) fn str_arg(a: &Value, k: &str) -> Option<String> {
    a.get(k)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

pub(super) fn int_arg(a: &Value, k: &str) -> Option<i64> {
    match a.get(k)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

const NOT_POSIX_TAB: &str = "Shell server ini tidak merespons seperti shell POSIX (sh/bash/zsh). Agen GoShell saat ini hanya mendukung server Linux/Unix. Bila keliru (mis. server sangat lambat), pengguna bisa menutup tab server itu lalu mencoba lagi.";

impl Hub {
    pub fn new(term: Arc<dyn Terminals>, approver: Arc<dyn Approver>, timing: Timing) -> Arc<Self> {
        let hub = Arc::new_cyclic(|me| Self {
            me: me.clone(),
            term,
            approver,
            bridge: OnceLock::new(),
            tabs: Mutex::new(HashMap::new()),
            agents: Mutex::new(HashMap::new()),
            non_posix: Mutex::new(HashSet::new()),
            timing,
        });
        // Gema yang disembunyikan terlalu lama (penanda tidak datang) dikembalikan ke layar
        let weak = Arc::downgrade(&hub);
        let period = timing.ms(500);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(period).await;
                let Some(h) = weak.upgrade() else { break };
                h.tick();
            }
        });
        hub
    }

    pub fn set_bridge(&self, bridge: &Arc<Bridge>) {
        let _ = self.bridge.set(Arc::downgrade(bridge));
    }

    fn me(&self) -> Arc<Hub> {
        self.me.upgrade().expect("hub masih hidup")
    }

    // ================================================================ agen

    /// Catat agen yang diluncurkan (token dari bridge) dan tab agennya. `on_stop` = pembersihan khusus agen.
    pub fn add_agent(
        &self,
        ctx: Arc<AgentCtx>,
        agent_tab: Option<String>,
        on_stop: Option<Box<dyn FnOnce() + Send>>,
    ) {
        self.agents.lock().unwrap().insert(
            ctx.token.clone(),
            AgentEntry {
                ctx,
                agent_tab,
                on_stop,
            },
        );
        self.term.changed();
    }

    pub fn set_agent_tab(&self, ctx: &AgentCtx, sid: &str) {
        if let Some(a) = self.agents.lock().unwrap().get_mut(&ctx.token) {
            a.agent_tab = Some(sid.into());
        }
    }

    fn agent_tab_of(&self, ctx: &AgentCtx) -> Option<String> {
        self.agents
            .lock()
            .unwrap()
            .get(&ctx.token)
            .and_then(|a| a.agent_tab.clone())
    }

    /// Agen pemilik tab agen `sid`.
    pub fn agent_of_tab(&self, sid: &str) -> Option<Arc<AgentCtx>> {
        self.agents
            .lock()
            .unwrap()
            .values()
            .find(|a| a.agent_tab.as_deref() == Some(sid) && !a.ctx.is_revoked())
            .map(|a| a.ctx.clone())
    }

    pub fn agent_by_token(&self, token: &str) -> Option<Arc<AgentCtx>> {
        self.agents
            .lock()
            .unwrap()
            .get(token)
            .map(|a| a.ctx.clone())
    }

    /// Ringkasan untuk UI: agen aktif, tab agennya, dan tab server yang dikendalikannya.
    pub fn snapshot(&self) -> Vec<AgentView> {
        let tabs = self.tabs.lock().unwrap();
        let agents = self.agents.lock().unwrap();
        let mut out: Vec<AgentView> = agents
            .values()
            .filter(|a| !a.ctx.is_revoked())
            .map(|a| AgentView {
                token_hint: a.ctx.token.chars().take(8).collect(),
                agent: a.ctx.agent.clone(),
                label: a.ctx.label.clone(),
                agent_tab: a.agent_tab.clone(),
                tabs: tabs
                    .iter()
                    .filter(|(_, t)| Arc::ptr_eq(&t.owner, &a.ctx))
                    .map(|(sid, t)| TabView {
                        session_id: sid.clone(),
                        tab_id: tab_id(sid),
                        busy: t.current.is_some(),
                        taken_over: t.taken_over,
                        running: t.current.as_ref().map(|p| at::clip(&p.command, 80)),
                    })
                    .collect(),
            })
            .collect();
        out.sort_by(|a, b| a.label.cmp(&b.label));
        out
    }

    /// Kill switch: cabut token, hentikan perintah aktif, lepaskan semua tab agen ini.
    pub fn stop(&self, ctx: &Arc<AgentCtx>, closing: bool) {
        let revoked = match self.bridge.get().and_then(Weak::upgrade) {
            Some(b) => b.revoke(ctx),
            None => !ctx.is_revoked(),
        };
        let entry = self.agents.lock().unwrap().remove(&ctx.token);
        if !revoked && entry.is_none() {
            return;
        }
        let released: Vec<(String, Option<Arc<Pending>>, Vec<u8>)> = {
            let mut tabs = self.tabs.lock().unwrap();
            let sids: Vec<String> = tabs
                .iter()
                .filter(|(_, t)| Arc::ptr_eq(&t.owner, ctx))
                .map(|(s, _)| s.clone())
                .collect();
            sids.into_iter()
                .filter_map(|s| {
                    tabs.remove(&s)
                        .map(|mut t| (s, t.current.take(), t.stream.cancel()))
                })
                .collect()
        };
        for (sid, cur, flushed) in released {
            if !flushed.is_empty() {
                self.term.emit(&sid, flushed);
            }
            if let Some(p) = cur {
                let term = self.term.clone();
                tokio::spawn(async move {
                    let _ = term.write(&sid, vec![3]).await;
                });
                p.cancel("Agen dihentikan pengguna.");
            }
        }
        if let Some(f) = entry.and_then(|e| e.on_stop) {
            f();
        }
        self.audit(
            "ai.kill",
            &ctx.label,
            if closing {
                "tab agen ditutup"
            } else {
                "tombol Hentikan agen"
            },
            true,
        );
        if !closing {
            self.term.flash(&format!(
                "Agen {} dihentikan — aksesnya ke server dicabut",
                ctx.label
            ));
        }
        self.term.changed();
    }

    /// Hentikan semua agen (vault dikunci / aplikasi ditutup).
    pub fn stop_all(&self) {
        let all: Vec<Arc<AgentCtx>> = self
            .agents
            .lock()
            .unwrap()
            .values()
            .map(|a| a.ctx.clone())
            .collect();
        for c in all {
            self.stop(&c, true);
        }
    }

    // ================================================================ kait dari sesi terminal

    /// Tab ini dikendalikan agen (output harus lewat [`Hub::output`]).
    pub fn is_agent_tab(&self, sid: &str) -> bool {
        self.tabs.lock().unwrap().contains_key(sid)
    }

    /// Output tab (dari loop sesi). Hasil: byte yang diteruskan ke layar.
    pub fn output(&self, sid: &str, data: &[u8]) -> Vec<u8> {
        let mut finished = None;
        let fwd = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(sid) else {
                return data.to_vec();
            };
            st.got_data = true;
            let (fwd, done) = st.stream.feed(data);
            if let Some(d) = done {
                if let Some(p) = st.current.clone().filter(|p| p.nonce == d.nonce) {
                    {
                        let mut s = p.st.lock().unwrap();
                        s.exit = Some(d.exit.unwrap_or(-1));
                        s.ended = Some(Instant::now());
                        if !p.probe {
                            s.output = Some(d.text);
                            s.truncated = d.truncated;
                        }
                    }
                    st.current = None;
                    if !p.probe {
                        st.last = Some(p.clone());
                    }
                    finished = Some((p, st.owner.agent.clone()));
                }
            }
            fwd
        };
        if let Some((p, agent)) = finished {
            if !p.probe {
                let s = p.st.lock().unwrap();
                let ms = s.ended.unwrap().duration_since(p.started).as_millis();
                let detail = format!(
                    "{agent} · {} · exit {} · {ms} ms · output {} · {}",
                    p.verdict.class.label(),
                    s.exit.unwrap_or(-1),
                    at::sha256_short(s.output.as_deref().unwrap_or("")),
                    at::clip(&p.command, 600)
                );
                let ok = s.exit == Some(0);
                drop(s);
                self.audit("ai.exec", &p.server, &detail, ok);
            }
            p.done.send_replace(true);
            self.term.changed();
        }
        fwd
    }

    fn tick(&self) {
        let now = Instant::now();
        let flushed: Vec<(String, Vec<u8>)> = self
            .tabs
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|(_, t)| t.stream.hidden_stale(now))
            .map(|(s, t)| (s.clone(), t.stream.flush_hidden()))
            .collect();
        for (sid, data) in flushed {
            self.term.emit(&sid, data);
        }
    }

    /// Ketikan pengguna di tab yang dikendalikan agen. Saat perintah agen berjalan: dianggap menjawab prompt
    /// (mis. [y/N]) — kecuali Ctrl+C, yang menghentikan perintah dan mengambil alih tab. Saat tidak ada perintah
    /// agen: ambil alih tab. Balasan otomatis terminal (posisi kursor, fokus, dll.) bukan ketikan: diabaikan.
    pub fn user_typed(&self, sid: &str, input: &[u8]) {
        if crate::terminal_reply::is_auto_reply(input) {
            return;
        }
        let (flushed, events) = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(sid) else { return };
            let flushed = st.stream.flush_hidden();
            // Sudah diambil alih, agen dicabut, atau menjawab prompt perintah yang berjalan (bukan Ctrl+C)
            if st.taken_over || st.owner.is_revoked() || st.current.is_some() && !input.contains(&3)
            {
                (flushed, None)
            } else {
                let mut interrupted = None;
                if let Some(p) = st.current.take() {
                    st.stream.cancel();
                    st.last = Some(p.clone());
                    interrupted = Some(p);
                }
                st.taken_over = true;
                (flushed, Some((st.owner.agent.clone(), interrupted)))
            }
        };
        if !flushed.is_empty() {
            self.term.emit(sid, flushed);
        }
        let Some((agent, interrupted)) = events else {
            return;
        };
        let server = self.server_of(sid);
        if let Some(p) = interrupted {
            p.cancel("Perintah dihentikan pengguna (Ctrl+C).");
            self.audit(
                "ai.interrupt",
                &server,
                &format!("{agent} · Ctrl+C dari pengguna"),
                true,
            );
        }
        self.audit("ai.takeover", &server, &agent, true);
        self.term.flash("Tab diambil alih — agen tidak mengetik di sini sampai kamu klik kanan tab → Kembalikan ke agen");
        self.term.changed();
    }

    /// Kembalikan tab yang diambil alih ke agen.
    pub fn give_back(&self, sid: &str) {
        let (agent, cur) = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(sid) else { return };
            st.taken_over = false;
            st.stream.clear_tail();
            let cur = st.current.take();
            if let Some(p) = &cur {
                st.last = Some(p.clone());
            }
            (st.owner.agent.clone(), cur)
        };
        // Perintah yang belum memberi penanda selesai (mis. dihentikan Ctrl+C) dianggap selesai tanpa hasil
        if let Some(p) = cur {
            p.cancel("Perintah selesai tanpa penanda (tab sempat diambil alih pengguna).");
        }
        self.audit("ai.release", &self.server_of(sid), &agent, true);
        self.term.changed();
    }

    /// Pengguna membatalkan perintah agen yang sedang berjalan (Ctrl+C dari menu).
    pub fn interrupt(&self, sid: &str) {
        let (agent, p, flushed) = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(sid) else { return };
            let Some(p) = st.current.take() else { return };
            let flushed = st.stream.cancel();
            st.last = Some(p.clone());
            (st.owner.agent.clone(), p, flushed)
        };
        if !flushed.is_empty() {
            self.term.emit(sid, flushed);
        }
        let term = self.term.clone();
        let s = sid.to_string();
        tokio::spawn(async move {
            let _ = term.write(&s, vec![3]).await;
        });
        p.cancel("Perintah dihentikan pengguna (Ctrl+C).");
        self.audit("ai.interrupt", &self.server_of(sid), &agent, true);
        self.term.changed();
    }

    /// Tab ditutup: tab server → batalkan perintah yang ditunggu; tab agen → cabut aksesnya.
    pub fn closed(&self, sid: &str) {
        let removed = self.tabs.lock().unwrap().remove(sid);
        if let Some(mut st) = removed {
            // Hasil uji shell non-POSIX berlaku selama tab server itu ada; tab baru diuji ulang
            self.non_posix.lock().unwrap().remove(&st.host_id);
            if let Some(p) = st.current.take() {
                p.cancel("Tab ditutup pengguna.");
            }
            self.term.changed();
        }
        if let Some(ctx) = self.agent_of_tab(sid) {
            self.stop(&ctx, true);
        }
    }

    fn server_of(&self, sid: &str) -> String {
        let host = self
            .tabs
            .lock()
            .unwrap()
            .get(sid)
            .map(|t| t.host_id.clone());
        host.and_then(|h| self.name_for(&h))
            .unwrap_or_else(|| tab_id(sid))
    }

    fn audit(&self, kind: &str, target: &str, detail: &str, ok: bool) {
        self.term.audit(kind, target, &redact_secrets(detail), ok);
    }

    // ================================================================ alat

    async fn call_tool(&self, ctx: Arc<AgentCtx>, name: &str, args: Value) -> (String, bool) {
        if ctx.is_revoked() {
            return ("Akses agen sudah dihentikan pengguna.".into(), true);
        }
        match name {
            "daftar_server" => (self.list_servers(&ctx), false),
            "jalankan" => self.run(&ctx, &args).await,
            "baca_layar" => self.read_screen(&ctx, &args),
            "status_tab" => (self.tab_status(&ctx, &args), false),
            "daftar_skrinsut" => self.list_shots(&ctx, &args).await,
            "ambil_skrinsut" => self.get_shots(&ctx, &args).await,
            "skrinsut_terminal" => self.terminal_shot(&ctx, &args).await,
            _ => (format!("Alat tidak dikenal: {name}"), true),
        }
    }

    /// Server untuk agen: satu entri per kelompok salinan identik, sehingga host yang sama yang dibagikan ke
    /// beberapa team tidak muncul sebagai server berbeda.
    fn servers(&self) -> Vec<ServerEntry> {
        servers::build(self.term.hosts())
    }

    /// Nama server (seperti di daftar_server) untuk salinan host mana pun.
    fn name_for(&self, host_id: &str) -> Option<String> {
        servers::of(&self.servers(), host_id).map(|e| e.name.clone())
    }

    fn entry_non_posix(&self, e: &ServerEntry) -> bool {
        let np = self.non_posix.lock().unwrap();
        e.copy_ids.iter().any(|i| np.contains(i))
    }

    fn list_servers(&self, ctx: &Arc<AgentCtx>) -> String {
        // Server milik Team ikut tersedia untuk agen (pengguna memang punya aksesnya)
        let entries = self.servers();
        if entries.is_empty() {
            return "Vault GoShell tidak berisi server.".into();
        }
        let own: Vec<(String, String)> = self
            .tabs
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, t)| Arc::ptr_eq(&t.owner, ctx))
            .map(|(s, t)| (t.host_id.clone(), s.clone()))
            .collect();
        let mut out = format!(
            "{} server (pakai label sebagai parameter 'server'):\n",
            entries.len()
        );
        for e in &entries {
            let h = &e.primary;
            let mut parts = vec![e.name.clone()];
            if let Some(g) = h.group.as_ref().filter(|g| !g.trim().is_empty()) {
                parts.push(format!("grup: {g}"));
            }
            if !h.tags.is_empty() {
                parts.push(format!("tag: {}", h.tags.join(", ")));
            }
            if let Some(os) = h.os.as_ref().filter(|o| !o.trim().is_empty()) {
                parts.push(format!("OS: {os}"));
            }
            if policy::unsupported_os(h.os.as_deref()).is_some() || self.entry_non_posix(e) {
                parts.push("tidak didukung agen (bukan shell POSIX)".into());
            }
            let teams = e.teams();
            if !teams.is_empty() {
                parts.push(format!("milik Team: {}", teams.join(", ")));
            }
            if e.copy_ids.iter().any(|i| !self.term.open_sessions(i).is_empty()) {
                parts.push("tersambung".into());
            }
            for (_, sid) in own
                .iter()
                .filter(|(hid, s)| e.has(hid) && self.term.is_open(s))
            {
                parts.push(format!("tab_id: {} (dipakai agen)", tab_id(sid)));
            }
            out.push_str(&format!("- {}\n", parts.join(" · ")));
        }
        out.trim_end().to_string()
    }

    pub(super) fn is_taken_over(&self, sid: &str) -> bool {
        self.tabs.lock().unwrap().get(sid).is_some_and(|t| t.taken_over)
    }

    /// Nama tab server untuk teks persetujuan/audit (label host).
    pub(super) fn tab_title(&self, sid: &str) -> String {
        let host = self.tabs.lock().unwrap().get(sid).map(|t| t.host_id.clone()).unwrap_or_default();
        self.name_for(&host).unwrap_or_else(|| tab_id(sid))
    }

    pub(super) fn find_tab(&self, ctx: &Arc<AgentCtx>, tid: &str) -> Option<String> {
        let tid = tid.trim().to_lowercase();
        self.tabs
            .lock()
            .unwrap()
            .iter()
            .find(|(s, t)| tab_id(s) == tid && Arc::ptr_eq(&t.owner, ctx))
            .map(|(s, _)| s.clone())
    }

    fn busy(&self, sid: Option<&str>) -> Option<(String, bool)> {
        let sid = sid?;
        let tabs = self.tabs.lock().unwrap();
        let st = tabs.get(sid)?;
        if st.taken_over {
            return Some((
                format!(
                    "status: diambil_alih\ntab_id: {}\nPengguna sedang memakai tab ini. Tunggu pengguna mengembalikannya ke agen.",
                    tab_id(sid)
                ),
                true,
            ));
        }
        st.current.as_ref().map(|c| {
            (format!("status: sibuk\ntab_id: {}\nTab masih menjalankan: {}\nPantau dengan status_tab.", tab_id(sid), c.command), true)
        })
    }

    async fn run(&self, ctx: &Arc<AgentCtx>, args: &Value) -> (String, bool) {
        let Some(mut cmd) = str_arg(args, "perintah").map(|c| c.trim().to_string()) else {
            return ("Parameter 'perintah' kosong.".into(), true);
        };
        let reason = at::visible(&str_arg(args, "alasan").unwrap_or_default());
        let wait = int_arg(args, "tunggu_dtk").unwrap_or(120).clamp(5, 600) as u64;

        let entries = self.servers();
        let (mut tab, host, entry): (Option<String>, HostInfo, ServerEntry) = if let Some(tid) = str_arg(args, "tab_id")
        {
            let Some(sid) = self.find_tab(ctx, &tid) else {
                return (
                    format!(
                        "Tab {tid} tidak dikenal atau bukan milik agen ini. Pakai parameter 'server'."
                    ),
                    true,
                );
            };
            let hid = self
                .tabs
                .lock()
                .unwrap()
                .get(&sid)
                .map(|t| t.host_id.clone())
                .unwrap_or_default();
            let Some(e) = servers::of(&entries, &hid) else {
                return ("Server tab ini sudah tidak ada di vault.".into(), true);
            };
            // Tab tetap memakai salinan yang dibukanya; nama & cek mengikuti kelompoknya
            let h = self
                .term
                .hosts()
                .into_iter()
                .find(|h| h.id == hid)
                .unwrap_or_else(|| e.primary.clone());
            (Some(sid), h, e.clone())
        } else if let Some(sv) = str_arg(args, "server") {
            let Some(e) = servers::find(&entries, &sv) else {
                return (
                    format!(
                        "Server \"{sv}\" tidak ada. Panggil daftar_server untuk melihat nama yang tersedia."
                    ),
                    true,
                );
            };
            // Pakai ulang tab agen yang terbuka dari salinan mana pun dalam kelompok ini
            let sid = self
                .tabs
                .lock()
                .unwrap()
                .iter()
                .filter(|(s, t)| {
                    Arc::ptr_eq(&t.owner, ctx) && e.has(&t.host_id) && self.term.is_open(s)
                })
                .map(|(s, _)| s.clone())
                .next();
            (sid, e.primary.clone(), e.clone())
        } else {
            return (
                "Isi parameter 'server' (label dari daftar_server) atau 'tab_id'.".into(),
                true,
            );
        };
        let server = entry.name.clone();

        let os_why = policy::unsupported_os(host.os.as_deref()).or_else(|| {
            self.entry_non_posix(&entry)
                .then(|| NOT_POSIX_TAB.to_string())
        });
        if let Some(why) = os_why {
            self.audit(
                "ai.denied",
                &server,
                &format!("{} · kebijakan (bukan POSIX) · {cmd}", ctx.agent),
                false,
            );
            return (
                format!("status: tidak_didukung\nserver: {server}\nalasan: {why}"),
                true,
            );
        }
        // Karakter kontrol/tak terlihat bisa membuat yang dijalankan berbeda dari yang terlihat di dialog
        if let Some(hidden) = at::hidden_chars_reason(&cmd) {
            self.audit(
                "ai.denied",
                &server,
                &format!(
                    "{} · kebijakan (karakter tersembunyi) · {}",
                    ctx.agent,
                    at::visible(&cmd)
                ),
                false,
            );
            return (
                format!(
                    "status: ditolak_kebijakan\nalasan: {hidden} Kirim ulang perintah hanya dengan teks biasa."
                ),
                true,
            );
        }
        let mut verdict = policy::classify(&cmd);
        if verdict.class == AgentClass::Interactive {
            self.audit(
                "ai.denied",
                &server,
                &format!("{} · kebijakan (interaktif) · {cmd}", ctx.agent),
                false,
            );
            return (
                format!(
                    "status: ditolak_kebijakan\nalasan: {}",
                    verdict.reason.unwrap_or_default()
                ),
                true,
            );
        }
        if let Some(b) = self.busy(tab.as_deref()) {
            return b;
        }

        let warning = matches!(
            verdict.class,
            AgentClass::Dangerous | AgentClass::Sensitive | AgentClass::Uncertain
        )
        .then(|| verdict.reason.clone())
        .flatten();
        let req = ApprovalRequest {
            id: at::new_nonce(),
            agent: ctx.agent.clone(),
            agent_label: ctx.label.clone(),
            server: server.clone(),
            command: cmd.clone(),
            reason: reason.clone(),
            class: verdict.class,
            class_label: verdict.class.label().into(),
            warning,
            shots: None,
            title: None,
        };
        self.term.flash(&format!(
            "🤖 {} meminta izin menjalankan perintah di {server}",
            ctx.label
        ));
        let approved = self.approver.ask(req).await;
        if ctx.is_revoked() {
            return ("Akses agen sudah dihentikan pengguna.".into(), true);
        }
        let Some(approved) = approved
            .map(|a| {
                a.replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .trim()
                    .to_string()
            })
            .filter(|a| !a.is_empty())
        else {
            self.audit(
                "ai.denied",
                &server,
                &format!("{} · pengguna · {cmd}", ctx.agent),
                false,
            );
            return ("status: ditolak\nPengguna menolak perintah ini. Jangan mengulang perintah yang sama; tanyakan pengguna bila perlu.".into(), true);
        };
        // "Diedit" hanya bila isinya benar-benar berubah (beda CRLF / spasi di ujung baris bukan editan pengguna);
        // bila tidak diedit, yang dijalankan tetap teks asli agen
        let edited = at::normalize_command(&approved) != at::normalize_command(&cmd);
        if edited {
            cmd = approved;
            if let Some(h) = at::hidden_chars_reason(&cmd) {
                return (format!("status: ditolak_kebijakan\nalasan: {h}"), true);
            }
            verdict = policy::classify(&cmd);
            if verdict.class == AgentClass::Interactive {
                return (
                    format!(
                        "status: ditolak_kebijakan\nalasan: {}",
                        verdict.reason.unwrap_or_default()
                    ),
                    true,
                );
            }
        }

        let sid = match tab
            .take()
            .filter(|s| self.term.is_open(s) && self.is_agent_tab(s))
        {
            Some(s) => s,
            None => self.open_tab(ctx, &host),
        };
        if let Some(b) = self.busy(Some(&sid)) {
            return b;
        }
        if !self.wait_ready(&sid, self.timing.ms(45_000)).await {
            return (
                format!(
                    "status: belum_tersambung\nserver: {server}\ntab_id: {}\nTab belum siap. Bisa jadi menunggu konfirmasi host key atau login. Coba lagi sebentar lagi.",
                    tab_id(&sid)
                ),
                true,
            );
        }
        let env_ready = self
            .tabs
            .lock()
            .unwrap()
            .get(&sid)
            .is_some_and(|t| t.env_ready);
        if !env_ready {
            if let Some(err) = self.probe(ctx, &sid, &host, &server, &cmd).await {
                return err;
            }
        }

        let p = Pending::new(&cmd, verdict, &server, false);
        let flushed = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(&sid) else {
                return (
                    "status: tab_ditutup\nTab ditutup sebelum perintah dijalankan.".into(),
                    true,
                );
            };
            st.current = Some(p.clone());
            st.last_reported = false;
            st.stream.expect(&p.nonce, &cmd, &ctx.label)
        };
        if !flushed.is_empty() {
            self.term.emit(&sid, flushed);
        }
        let wrapped = match at::wrap(&cmd, &p.nonce) {
            Ok(w) => w,
            Err(e) => {
                self.abandon(&sid, &p);
                return (format!("status: ditolak_kebijakan\nalasan: {e}"), true);
            }
        };
        if let Err(e) = self.term.write(&sid, wrapped.into_bytes()).await {
            self.abandon(&sid, &p);
            return (
                format!(
                    "status: terputus\nserver: {server}\ntab_id: {}\n{e}",
                    tab_id(&sid)
                ),
                true,
            );
        }
        self.term.changed();

        let status = self
            .wait_for(ctx, &sid, &p, self.timing.ms(wait * 1000))
            .await;
        if status == "selesai" {
            if let Some(st) = self.tabs.lock().unwrap().get_mut(&sid) {
                st.last_reported = true;
            }
        }
        let screen = match status.as_str() {
            "masih_berjalan" => Some(self.screen_text(&sid, 30)),
            "menunggu_input" => Some(self.screen_text(&sid, 15)),
            _ => None,
        };
        let ok = matches!(
            status.as_str(),
            "selesai" | "masih_berjalan" | "menunggu_input"
        );
        (self.format(&sid, &p, &status, edited, screen), !ok)
    }

    /// Lepaskan perintah yang batal dikirim.
    fn abandon(&self, sid: &str, p: &Arc<Pending>) {
        let flushed = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(sid) else { return };
            if st.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, p)) {
                st.current = None;
            }
            st.stream.cancel()
        };
        if !flushed.is_empty() {
            self.term.emit(sid, flushed);
        }
        p.cancel("Perintah tidak terkirim.");
    }

    /// Lingkungan non-interaktif sekaligus uji shell POSIX: penanda selesai harus kembali. None = berhasil.
    async fn probe(
        &self,
        ctx: &Arc<AgentCtx>,
        sid: &str,
        host: &HostInfo,
        server: &str,
        cmd: &str,
    ) -> Option<(String, bool)> {
        let probe = Pending::new(
            "(persiapan tab agen)",
            AgentVerdict {
                class: AgentClass::Normal,
                reason: None,
            },
            server,
            true,
        );
        let flushed = {
            let mut tabs = self.tabs.lock().unwrap();
            let st = tabs.get_mut(sid)?;
            st.current = Some(probe.clone());
            st.stream.expect(&probe.nonce, "", at::ENV_NOTE)
        };
        if !flushed.is_empty() {
            self.term.emit(sid, flushed);
        }
        let wrapped =
            at::wrap_in(at::ENV_COMMAND, &probe.nonce, true).expect("ENV_COMMAND lolos pembungkus");
        let _ = self.term.write(sid, wrapped.into_bytes()).await;
        let mut rx = probe.done.subscribe();
        let _ = tokio::time::timeout(self.timing.ms(12_000), rx.wait_for(|v| *v)).await;
        let ok = probe.is_done() && probe.exit().is_some();
        let still_open = {
            let mut tabs = self.tabs.lock().unwrap();
            match tabs.get_mut(sid) {
                Some(st) => {
                    if st.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, &probe)) {
                        st.current = None;
                        let f = st.stream.cancel();
                        if !f.is_empty() {
                            self.term.emit(sid, f);
                        }
                    }
                    if ok {
                        st.env_ready = true;
                    }
                    true
                }
                None => false,
            }
        };
        if ok {
            self.wait_quiet(sid, self.timing.ms(300), self.timing.ms(2_000))
                .await;
            return None;
        }
        if !probe.is_done() && still_open && self.term.is_open(sid) {
            self.non_posix.lock().unwrap().insert(host.id.clone());
            self.audit(
                "ai.denied",
                server,
                &format!("{} · shell bukan POSIX · {cmd}", ctx.agent),
                false,
            );
            return Some((
                format!(
                    "status: tidak_didukung\nserver: {server}\ntab_id: {}\nalasan: Shell server ini tidak merespons seperti shell POSIX (sh/bash/zsh) — mis. Windows/PowerShell atau CLI perangkat jaringan. Agen GoShell saat ini hanya mendukung server Linux/Unix. Perintah tidak dijalankan. Bila keliru (mis. server sangat lambat), pengguna bisa menutup tab server itu lalu mencoba lagi.",
                    tab_id(sid)
                ),
                true,
            ));
        }
        let note = probe
            .st
            .lock()
            .unwrap()
            .end_note
            .clone()
            .unwrap_or_else(|| "tab terputus".into());
        Some((
            format!(
                "status: belum_tersambung\nserver: {server}\ntab_id: {}\nPersiapan tab gagal ({note}). Perintah tidak dijalankan.",
                tab_id(sid)
            ),
            true,
        ))
    }

    fn open_tab(&self, ctx: &Arc<AgentCtx>, host: &HostInfo) -> String {
        let sid = uuid::Uuid::new_v4().to_string();
        self.tabs
            .lock()
            .unwrap()
            .insert(sid.clone(), TabState::new(ctx.clone(), &host.id));
        // Tampilkan berdampingan dengan tab agen agar pengguna melihat langsung apa yang dikerjakan
        self.term
            .open_tab(&host.id, &sid, self.agent_tab_of(ctx).as_deref());
        let name = self
            .name_for(&host.id)
            .unwrap_or_else(|| at::server_name(&host.label, &host.id));
        self.audit("ai.tab.open", &name, &ctx.agent, true);
        sid
    }

    fn quiet_for(&self, sid: &str) -> Option<(Duration, bool, String)> {
        let tabs = self.tabs.lock().unwrap();
        let st = tabs.get(sid)?;
        Some((
            st.stream.last_output().elapsed(),
            st.got_data,
            st.stream.last_line(),
        ))
    }

    /// Tunggu tab tersambung dan shell siap: baris terakhir berupa prompt shell dan layar diam sebentar. Tanpa prompt
    /// yang dikenali (prompt kustom), cukup layar diam lebih lama. Mengetik sebelum prompt muncul membuat baris tampil
    /// dua kali (gema tty + gema readline) dan bisa tercampur banner login.
    async fn wait_ready(&self, sid: &str, max: Duration) -> bool {
        let until = Instant::now() + max;
        while Instant::now() < until {
            let Some((quiet, got, last)) = self.quiet_for(sid) else {
                return false;
            };
            if got && self.term.is_open(sid) {
                if quiet > self.timing.ms(400) && at::looks_like_shell_prompt(&last) {
                    return true;
                }
                if quiet > self.timing.ms(4_000) {
                    return true;
                }
            }
            tokio::time::sleep(self.timing.ms(150)).await;
        }
        false
    }

    async fn wait_quiet(&self, sid: &str, quiet: Duration, max: Duration) {
        let until = Instant::now() + max;
        tokio::time::sleep(self.timing.ms(150)).await;
        while Instant::now() < until && self.quiet_for(sid).is_some_and(|(q, _, _)| q < quiet) {
            tokio::time::sleep(self.timing.ms(100)).await;
        }
    }

    async fn wait_for(
        &self,
        ctx: &Arc<AgentCtx>,
        sid: &str,
        p: &Arc<Pending>,
        wait: Duration,
    ) -> String {
        let until = Instant::now() + wait;
        let mut rx = p.done.subscribe();
        loop {
            let _ = tokio::time::timeout(self.timing.ms(400), rx.wait_for(|v| *v)).await;
            if p.is_done() {
                let s = p.st.lock().unwrap();
                return if s.exit.is_some() {
                    "selesai".into()
                } else {
                    s.end_note.clone().unwrap_or_else(|| "dibatalkan".into())
                };
            }
            if ctx.is_revoked() {
                return "dihentikan".into();
            }
            let Some((quiet, _, last)) = self.quiet_for(sid) else {
                return "tab_ditutup".into();
            };
            if !self.term.is_open(sid) {
                return "terputus".into();
            }
            if self
                .tabs
                .lock()
                .unwrap()
                .get(sid)
                .is_some_and(|t| t.taken_over)
            {
                return "diambil_alih".into();
            }
            if quiet > self.timing.ms(4_000) && at::looks_like_input_prompt(&last) {
                self.term.flash(&format!(
                    "🤖 Perintah agen di {} menunggu input — lihat tab-nya",
                    p.server
                ));
                return "menunggu_input".into();
            }
            if Instant::now() >= until {
                return "masih_berjalan".into();
            }
        }
    }

    fn screen_text(&self, sid: &str, lines: usize) -> String {
        let text = self
            .tabs
            .lock()
            .unwrap()
            .get(sid)
            .map(|t| t.stream.tail_text(lines))
            .unwrap_or_default();
        at::for_agent(&text, 500, at::OUTPUT_MAX_BYTES).0
    }

    fn format(
        &self,
        sid: &str,
        p: &Pending,
        status: &str,
        edited: bool,
        screen: Option<String>,
    ) -> String {
        let mut out = format!(
            "status: {status}\nserver: {}\ntab_id: {}\nkelas: {}\n",
            p.server,
            tab_id(sid),
            p.verdict.class.label()
        );
        if edited {
            out.push_str(&format!(
                "catatan: pengguna mengedit perintah sebelum menyetujui; yang dijalankan:\n{}\n",
                p.command
            ));
        }
        let s = p.st.lock().unwrap();
        match status {
            "selesai" => {
                let (text, cut) = at::for_agent(
                    s.output.as_deref().unwrap_or(""),
                    at::OUTPUT_MAX_LINES,
                    at::OUTPUT_MAX_BYTES,
                );
                let ms = s
                    .ended
                    .unwrap_or_else(Instant::now)
                    .duration_since(p.started)
                    .as_millis();
                out.push_str(&format!(
                    "exit_code: {}\ndurasi_ms: {ms}\n",
                    s.exit.unwrap_or(-1)
                ));
                if cut || s.truncated {
                    out.push_str("output_dipotong: ya\n");
                }
                out.push_str("--- output ---\n");
                out.push_str(if text.is_empty() {
                    "(tidak ada output)"
                } else {
                    &text
                });
            }
            "masih_berjalan" => {
                out.push_str("Perintah masih berjalan (tidak dihentikan). Pantau dengan status_tab atau baca_layar.\n--- layar terakhir ---\n");
                out.push_str(&screen.unwrap_or_default());
            }
            "menunggu_input" => {
                out.push_str("Perintah tampak menunggu input. Pengguna sudah diberi tahu dan bisa menjawab langsung di tab. Jangan mengirim jawaban sebagai perintah baru; pantau dengan status_tab.\n--- layar terakhir ---\n");
                out.push_str(&screen.unwrap_or_default());
            }
            "diambil_alih" => {
                out.push_str("Pengguna mengambil alih tab ini. Tunggu sampai dikembalikan ke agen.")
            }
            _ => out.push_str(
                s.end_note
                    .as_deref()
                    .unwrap_or("Perintah tidak selesai normal."),
            ),
        }
        out
    }

    fn tab_status(&self, ctx: &Arc<AgentCtx>, args: &Value) -> String {
        let tid = str_arg(args, "tab_id").unwrap_or_default();
        let Some(sid) = self.find_tab(ctx, &tid) else {
            return format!("Tab {tid} tidak dikenal atau bukan milik agen ini.");
        };
        let (state, current, last) = {
            let mut tabs = self.tabs.lock().unwrap();
            let Some(st) = tabs.get_mut(&sid) else {
                return format!("Tab {tid} tidak dikenal atau bukan milik agen ini.");
            };
            let state = if st.taken_over {
                "diambil_alih"
            } else if st.current.is_some() {
                if st.stream.last_output().elapsed() > self.timing.ms(4_000)
                    && at::looks_like_input_prompt(&st.stream.last_line())
                {
                    "menunggu_input"
                } else {
                    "bekerja"
                }
            } else {
                "diam"
            };
            let last = if st.current.is_none() && !st.last_reported {
                st.last_reported = true;
                st.last.clone()
            } else {
                None
            };
            (state, st.current.clone(), last)
        };
        let koneksi = if self.term.is_open(&sid) {
            "tersambung"
        } else {
            "terputus"
        };
        let mut out = format!(
            "status: {state}\ntab_id: {}\nkoneksi: {koneksi}\n",
            tab_id(&sid)
        );
        if let Some(c) = current {
            out.push_str(&format!(
                "perintah_aktif: {}\nberjalan_dtk: {}\n--- layar terakhir ---\n{}",
                c.command,
                c.started.elapsed().as_secs(),
                self.screen_text(&sid, 20)
            ));
        } else if let Some(l) = last {
            let st = if l.exit().is_some() {
                "selesai"
            } else {
                "dibatalkan"
            };
            out.push_str("--- hasil perintah terakhir (belum dilaporkan) ---\n");
            out.push_str(&self.format(&sid, &l, st, false, None));
        }
        out.trim_end().to_string()
    }

    fn read_screen(&self, ctx: &Arc<AgentCtx>, args: &Value) -> (String, bool) {
        let tid = str_arg(args, "tab_id").unwrap_or_default();
        let Some(sid) = self.find_tab(ctx, &tid) else {
            return (
                format!("Tab {tid} tidak dikenal atau bukan milik agen ini."),
                true,
            );
        };
        let lines = int_arg(args, "baris").unwrap_or(100).clamp(1, 500) as usize;
        (
            format!(
                "tab_id: {}\n--- layar ---\n{}",
                tab_id(&sid),
                self.screen_text(&sid, lines)
            ),
            false,
        )
    }
}

impl ToolHost for Hub {
    fn call(&self, ctx: Arc<AgentCtx>, name: String, args: Value) -> ToolFuture {
        let hub = self.me();
        Box::pin(async move { hub.call_tool(ctx, &name, args).await })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabView {
    pub session_id: String,
    pub tab_id: String,
    pub busy: bool,
    pub taken_over: bool,
    pub running: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentView {
    pub token_hint: String,
    pub agent: String,
    pub label: String,
    pub agent_tab: Option<String>,
    pub tabs: Vec<TabView>,
}

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;
