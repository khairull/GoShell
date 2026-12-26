use crate::{
    local::LocalTerminal,
    state::{ApiError, ApiResult, Runtime},
};
use goshell_core::{ShellEvent, ShellOptions, ShellSession};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};
use tauri::{State, ipc::Channel};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

const OUTPUT_BUDGET: usize = 256 * 1024;

#[derive(Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WireEvent {
    Recording {
        active: bool,
        error: Option<String>,
    },
    Data {
        seq: u64,
        data: Vec<u8>,
    },
    SudoPrompt {
        reason: String,
    },
    SudoNotice {
        message: String,
    },
    Closed {
        exit_code: Option<u32>,
        error: Option<String>,
    },
}

enum Backend {
    Ssh(Arc<ShellSession>),
    Local(Arc<LocalTerminal>),
    Telnet(Arc<goshell_core::TelnetSession>),
    Serial(Arc<crate::serial::SerialSession>),
}

#[derive(Default)]
struct Flight {
    next: u64,
    acknowledged: u64,
    bytes: usize,
    frames: VecDeque<(u64, usize)>,
}
impl Flight {
    fn acknowledge(&mut self, seq: u64) -> ApiResult<()> {
        if seq > self.next {
            return Err(ApiError::new(
                "invalid_ack",
                "Nomor pengakuan belum dikirim",
            ));
        }
        if seq <= self.acknowledged {
            return Ok(());
        }
        while let Some(&(frame, size)) = self.frames.front() {
            if frame > seq {
                break;
            }
            self.frames.pop_front();
            self.bytes -= size;
        }
        self.acknowledged = seq;
        Ok(())
    }
}

pub struct TerminalEntry {
    pub recording: Mutex<Option<Arc<crate::recordings::ActiveRecording>>>,
    pub title: String,
    pub host_id: Option<String>,
    pub cols: AtomicU32,
    pub rows: AtomicU32,
    backend: Backend,
    sudo_guard: Option<Mutex<crate::sudo_guard::SudoGuard>>,
    cancel: CancellationToken,
    flight: Mutex<Flight>,
    wake: Notify,
    /// AGEN-AI: byte untuk layar di luar aliran output (gema tersembunyi yang dilepas hub agen).
    inject: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}
impl TerminalEntry {
    pub fn is_open(&self) -> bool {
        !self.cancel.is_cancelled()
    }
    /// AGEN-AI: tampilkan byte di layar tab (lewat loop output agar urutan & kontrol aliran terjaga).
    pub fn inject(&self, data: Vec<u8>) {
        if !data.is_empty() {
            let _ = self.inject.send(data);
        }
    }
    /// AGEN-AI: ketik ke proses tab atas nama agen — seperti ketikan pengguna (ikut dilacak SudoGuard), tetapi tidak
    /// dihitung sebagai pengguna mengambil alih tab.
    pub async fn agent_write(&self, data: Vec<u8>) -> Result<(), String> {
        if let Some(ref g) = self.sudo_guard {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                g.lock().unwrap_or_else(|e| e.into_inner()).on_input(&data);
            }));
        }
        let res = tokio::select! {
            _ = self.cancel.cancelled() => return Err("Sesi sudah ditutup".into()),
            r = async {
                match &self.backend {
                    Backend::Ssh(s) => s.write_wait(data).await.map_err(|e| e.to_string()),
                    Backend::Local(s) => s.write_wait(data).await.map_err(|e| e.message),
                    Backend::Telnet(s) => s.write_wait(data).await.map_err(|e| e.to_string()),
                    Backend::Serial(s) => s.write_wait(data).await.map_err(|e| e.message),
                }
            } => r,
        };
        res
    }
    pub fn close(&self) {
        crate::recordings::finish(self, None);
        self.cancel.cancel();
        self.wake.notify_waiters();
        match &self.backend {
            Backend::Ssh(s) => s.disconnect(),
            Backend::Local(s) => s.close(),
            Backend::Telnet(s) => s.close(),
            Backend::Serial(s) => s.close(),
        }
    }
    async fn reserve(&self, bytes: usize) -> Option<u64> {
        loop {
            let notified = self.wake.notified();
            {
                let mut state = self.flight.lock().unwrap();
                if state.bytes + bytes <= OUTPUT_BUDGET {
                    state.next += 1;
                    let seq = state.next;
                    state.bytes += bytes;
                    state.frames.push_back((seq, bytes));
                    return Some(seq);
                }
            }
            tokio::select! { _ = self.cancel.cancelled() => return None, _ = notified => {} }
        }
    }
    fn ack(&self, seq: u64) -> ApiResult<()> {
        let mut flight = self.flight.lock().unwrap();
        flight.acknowledge(seq)?;
        drop(flight);
        self.wake.notify_one();
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenTerminal {
    pub kind: String,
    pub host_id: Option<String>,
    pub cols: u32,
    pub rows: u32,
    pub request_id: String,
    pub address: Option<String>,
    pub port: Option<u16>,
    pub echo: Option<bool>,
    pub serial: Option<crate::serial::SerialOptions>,
    pub acknowledge_insecure: Option<bool>,
    pub auto_sudo: Option<bool>,
}

#[tauri::command]
pub async fn terminal_open(
    app: tauri::AppHandle,
    state: State<'_, Runtime>,
    request: OpenTerminal,
    output: Channel<WireEvent>,
) -> ApiResult<String> {
    let work = state.work()?;
    let title = request
        .host_id
        .as_ref()
        .and_then(|id| work.vault.hosts().into_iter().find(|h| &h.id == id))
        .map(|h| h.label)
        .or_else(|| agent_label(&request.kind))
        .unwrap_or_else(|| request.kind.clone());
    let id = request.request_id;
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(ApiError::new("invalid", "ID sesi tidak valid"));
    }
    let cancel = work.cancel.child_token();
    {
        let mut opening = work.opening.lock().unwrap();
        let sessions = work.terminals.lock().unwrap();
        if opening.len() + sessions.len() >= 24 {
            return Err(ApiError::new("limit", "Batas 24 sesi tercapai"));
        }
        if opening.contains_key(&id) || sessions.contains_key(&id) {
            return Err(ApiError::new("conflict", "ID sesi sudah digunakan"));
        }
        opening.insert(id.clone(), cancel.clone());
    }
    struct Opening {
        work: Arc<crate::state::Workspace>,
        id: String,
    }
    impl Drop for Opening {
        fn drop(&mut self) {
            self.work.opening.lock().unwrap().remove(&self.id);
        }
    }
    let opening = Opening {
        work: work.clone(),
        id: id.clone(),
    };
    let mut sudo_guard = None;
    #[cfg(target_os = "linux")]
    let mut agent_launch: Option<crate::agent::glue::Launch> = None;
    let (backend, mut events) = if request.kind == "ssh" {
        let mut target = work.target(
            request
                .host_id
                .as_deref()
                .ok_or_else(|| ApiError::new("invalid", "Pilih host"))?,
        )?;
        let host = work
            .vault
            .hosts()
            .into_iter()
            .find(|h| Some(&h.id) == request.host_id.as_ref());
        if let Some(ref host) = host {
            // Host milik Team dilarang meneruskan agent atau X11 lokal demi keamanan anggota
            if host.team_id.is_none() && (host.agent_forwarding || host.x11_forwarding) {
                target.forwarding = Some(
                    goshell_core::ForwardingOptions::new(
                        host.agent_forwarding,
                        if host.x11_forwarding {
                            Some(crate::config::x11(&state.data_dir)?)
                        } else {
                            None
                        },
                    )
                    .map_err(|e| work.error(e))?,
                );
            }
            if request.auto_sudo != Some(false)
                && host.password.as_deref().is_some_and(|p| !p.is_empty())
            {
                sudo_guard = Some(Mutex::new(crate::sudo_guard::SudoGuard::new(
                    host.username.clone(),
                )));
            }
        }
        let options = ShellOptions {
            term: "xterm-256color".into(),
            cols: request.cols,
            rows: request.rows,
            env: work
                .vault
                .hosts()
                .into_iter()
                .find(|h| Some(&h.id) == request.host_id.as_ref())
                .map(|h| h.env)
                .unwrap_or_default(),
        };
        let (session, events) = tokio::select! {
            _ = cancel.cancelled() => return Err(ApiError::new("cancelled", "Pembukaan sesi dibatalkan")),
            r = ShellSession::open_stream(target, options) => r.map_err(|e| work.error(e))?,
        };
        if let Some(command) = work
            .vault
            .hosts()
            .into_iter()
            .find(|h| Some(&h.id) == request.host_id.as_ref())
            .and_then(|h| h.startup_snippet)
            .filter(|s| !s.trim().is_empty())
        {
            if command.len() > 64 * 1024 {
                session.disconnect();
                return Err(ApiError::new("limit", "Perintah awal maksimal 64 KiB"));
            }
            tokio::select! {
                _ = cancel.cancelled() => {session.disconnect();return Err(ApiError::locked());},
                r = session.write_wait(format!("{command}\r").into_bytes()) => r.map_err(|e|work.error(e))?,
            }
        }
        (Backend::Ssh(session), events)
    } else if request.kind == "telnet" {
        if request.acknowledge_insecure != Some(true) {
            return Err(ApiError::new(
                "insecure",
                "Telnet mengirim data tanpa enkripsi. Konfirmasikan sebelum menghubungkan.",
            ));
        }
        let (session, events) = tokio::select! {_=cancel.cancelled()=>return Err(ApiError::locked()),r=goshell_core::TelnetSession::open(request.address.ok_or_else(||ApiError::new("invalid","Alamat Telnet belum diisi"))?,request.port.unwrap_or(23),request.cols,request.rows,request.echo.unwrap_or(false))=>r.map_err(|e|work.error(e))?};
        (Backend::Telnet(session), events)
    } else if request.kind == "serial" {
        let options = request
            .serial
            .ok_or_else(|| ApiError::new("invalid", "Konfigurasi serial belum diisi"))?;
        let (session, events) =
            tokio::task::spawn_blocking(move || crate::serial::SerialSession::open(options))
                .await
                .map_err(|_| ApiError::new("serial", "Pembukaan serial gagal"))??;
        (Backend::Serial(session), events)
    } else if let Some(agent) = request.kind.strip_prefix("agent:") {
        // AGEN-AI: tab Agen AI — CLI agen di PTY lokal dengan env bridge
        #[cfg(target_os = "linux")]
        {
            let (session, events, launch) = crate::agent::glue::launch_agent(
                &state,
                &app,
                agent,
                request.cols,
                request.rows,
            )?;
            agent_launch = Some(launch);
            (Backend::Local(session), events)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (agent, &app);
            return Err(ApiError::new("platform", "Agen AI hanya tersedia di Linux"));
        }
    } else {
        let shell = request.kind;
        let (session, events) = tokio::task::spawn_blocking(move || {
            LocalTerminal::open(&shell, request.cols, request.rows)
        })
        .await
        .map_err(|_| ApiError::new("task", "Gagal membuka terminal lokal"))??;
        (Backend::Local(session), events)
    };
    let log_id = if let Some(host_id) = request.host_id.as_ref() {
        let host = work.vault.hosts().into_iter().find(|h| &h.id == host_id);
        host.and_then(|h| {
            work.vault
                .start_log(h.id, h.label, format!("{}:{}", h.hostname, h.port))
                .ok()
        })
        .inspect(|id| {
            work.open_logs.lock().unwrap().insert(id.clone());
        })
    } else {
        None
    };
    let (inject, mut injected) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    // AGEN-AI: tab server yang dikendalikan agen — output lewat hub (penanda OSC 133, gema tersembunyi)
    #[cfg(target_os = "linux")]
    let agent_hub = state.agent_hub();
    let entry = Arc::new(TerminalEntry {
        recording: Mutex::new(None),
        title,
        host_id: request.host_id.clone(),
        cols: AtomicU32::new(request.cols),
        rows: AtomicU32::new(request.rows),
        backend,
        sudo_guard,
        cancel,
        flight: Mutex::new(Flight::default()),
        wake: Notify::new(),
        inject,
    });
    {
        let mut sessions = work.terminals.lock().unwrap();
        if entry.cancel.is_cancelled() {
            entry.close();
            return Err(ApiError::new("cancelled", "Pembukaan sesi dibatalkan"));
        }
        sessions.insert(id.clone(), entry.clone());
    }
    #[cfg(target_os = "linux")]
    if let Some(launch) = agent_launch {
        launch.attach(&id, &work);
    }
    drop(opening);
    let event_id = id.clone();
    let weak_work = Arc::downgrade(&work);
    tauri::async_runtime::spawn(async move {
        let mut closed_sent = false;
        let mut code = None;
        loop {
            let event = tokio::select! {
                _ = entry.cancel.cancelled() => break,
                Some(extra) = injected.recv() => {
                    let Some(seq) = entry.reserve(extra.len()).await else {
                        break;
                    };
                    if output.send(WireEvent::Data { seq, data: extra }).is_err() {
                        break;
                    }
                    continue;
                }
                e = events.recv() => e,
            };
            match event {
                Some(ShellEvent::Data(data)) => {
                    if let Err(error) = crate::recordings::capture(&entry, &data).await {
                        crate::recordings::finish(&entry, Some(error.message.clone()));
                        let _ = output.send(WireEvent::Recording {
                            active: false,
                            error: Some(error.message),
                        });
                    }
                    let sudo_action = entry.sudo_guard.as_ref().and_then(|g| {
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let mut guard = g.lock().unwrap_or_else(|e| e.into_inner());
                            let v = guard.on_output(&data);
                            (v, guard.reason.clone(), guard.prompt_user.clone())
                        }))
                        .ok()
                    });
                    #[cfg(target_os = "linux")]
                    let data = match &agent_hub {
                        Some(h) if h.is_agent_tab(&event_id) => h.output(&event_id, &data),
                        _ => data,
                    };
                    if !data.is_empty() {
                        let Some(seq) = entry.reserve(data.len()).await else {
                            break;
                        };
                        if output.send(WireEvent::Data { seq, data }).is_err() {
                            break;
                        }
                    }
                    if let Some((verdict, reason, prompt_user)) = sudo_action {
                        use crate::sudo_guard::SudoVerdict;
                        match verdict {
                            SudoVerdict::None => {}
                            SudoVerdict::Fill => {
                                if let (Some(w), Some(hid)) =
                                    (weak_work.upgrade(), entry.host_id.clone())
                                {
                                    let entry_clone = entry.clone();
                                    let out_clone = output.clone();
                                    tokio::spawn(async move {
                                        tokio::time::sleep(std::time::Duration::from_millis(80))
                                            .await;
                                        let pw = w
                                            .vault
                                            .hosts()
                                            .into_iter()
                                            .find(|h| h.id == hid)
                                            .and_then(|h| h.password);
                                        let Some(pw) = pw.filter(|p| !p.is_empty()) else {
                                            return;
                                        };
                                        let still_ok = entry_clone
                                            .sudo_guard
                                            .as_ref()
                                            .is_some_and(|g| {
                                                let mut guard =
                                                    g.lock().unwrap_or_else(|e| e.into_inner());
                                                if guard.prompt_still_waiting() {
                                                    guard.mark_filled();
                                                    true
                                                } else {
                                                    false
                                                }
                                            });
                                        if still_ok {
                                            if let Backend::Ssh(ref s) = entry_clone.backend {
                                                let _ = s
                                                    .write_wait(format!("{pw}\r").into_bytes())
                                                    .await;
                                                let _ = out_clone.send(WireEvent::SudoNotice {
                                                    message: "Password sudo diisi otomatis (SudoGuard)."
                                                        .into(),
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                            SudoVerdict::Confirm => {
                                let _ = output.send(WireEvent::SudoPrompt { reason });
                            }
                            SudoVerdict::OtherUser => {
                                let _ = output.send(WireEvent::SudoNotice {
                                    message: format!(
                                        "Prompt sudo meminta password untuk user '{prompt_user}' (tidak diisi otomatis)."
                                    ),
                                });
                            }
                        }
                    }
                }
                Some(ShellEvent::Closed { exit_code, error }) => {
                    code = exit_code.map(|c| c as i32);
                    let _ = output.send(WireEvent::Closed { exit_code, error });
                    closed_sent = true;
                    break;
                }
                None => break,
            }
        }
        entry.close();
        #[cfg(target_os = "linux")]
        if let Some(h) = &agent_hub {
            h.closed(&event_id);
        }
        if !closed_sent {
            let _ = output.send(WireEvent::Closed {
                exit_code: None,
                error: None,
            });
        }
        if let Some(work) = weak_work.upgrade() {
            work.terminals.lock().unwrap().remove(&event_id);
            if let Some(log_id) = log_id {
                let _ = work.vault.finish_log(log_id.clone(), code);
                work.open_logs.lock().unwrap().remove(&log_id);
            }
        }
    });
    Ok(id)
}

#[tauri::command]
pub async fn terminal_input(
    state: State<'_, Runtime>,
    session_id: String,
    data: Vec<u8>,
) -> ApiResult<()> {
    if data.len() > 64 * 1024 {
        return Err(ApiError::new(
            "input_limit",
            "Input maksimal 64 KiB per pengiriman",
        ));
    }
    let work = state.work()?;
    let session = work
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi sudah ditutup"))?;
    // AGEN-AI: ketikan pengguna di tab yang dikendalikan agen = menjawab prompt, Ctrl+C, atau ambil alih
    #[cfg(target_os = "linux")]
    if let Some(h) = state.agent_hub().filter(|h| h.is_agent_tab(&session_id)) {
        h.user_typed(&session_id, &data);
    }
    // Balasan otomatis xterm.js tetap dikirim ke server, tetapi bukan ketikan pengguna
    let typed = !crate::terminal_reply::is_auto_reply(&data);
    if let Some(g) = session.sudo_guard.as_ref().filter(|_| typed) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            g.lock().unwrap_or_else(|e| e.into_inner()).on_input(&data);
        }));
    }
    tokio::select! {
        _ = session.cancel.cancelled() => Err(ApiError::new("closed", "Sesi sudah ditutup")),
        result = async { match &session.backend { Backend::Ssh(s) => s.write_wait(data).await.map_err(|e| work.error(e)), Backend::Local(s) => s.write_wait(data).await, Backend::Telnet(s)=>s.write_wait(data).await.map_err(|e|work.error(e)),Backend::Serial(s)=>s.write_wait(data).await } } => result,
    }
}

#[tauri::command]
pub fn terminal_resize(
    state: State<'_, Runtime>,
    session_id: String,
    cols: u32,
    rows: u32,
) -> ApiResult<()> {
    let work = state.work()?;
    let session = work
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi sudah ditutup"))?;
    match &session.backend {
        Backend::Ssh(s) => s.resize(cols, rows),
        Backend::Local(s) => s.resize(cols, rows),
        Backend::Telnet(s) => s.resize(cols, rows),
        Backend::Serial(_) => {}
    }
    session.cols.store(cols, Ordering::Relaxed);
    session.rows.store(rows, Ordering::Relaxed);
    if let Some(r) = session.recording.lock().unwrap().clone() {
        tauri::async_runtime::spawn_blocking(move || {
            let _ = r.writer.lock().unwrap().resize(cols, rows);
        });
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_ack(state: State<'_, Runtime>, session_id: String, seq: u64) -> ApiResult<()> {
    let work = state.work()?;
    let session = work.terminals.lock().unwrap().get(&session_id).cloned();
    if let Some(s) = session {
        s.ack(seq)?;
    }
    Ok(())
}

#[tauri::command]
pub fn terminal_close(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let work = state.work()?;
    if let Some(cancel) = work.opening.lock().unwrap().remove(&session_id) {
        cancel.cancel();
    }
    if let Some(s) = work.terminals.lock().unwrap().remove(&session_id) {
        s.close();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn acknowledgements_release_only_already_sent_frames() {
        let mut f = Flight::default();
        f.next = 2;
        f.bytes = 30;
        f.frames.extend([(1, 10), (2, 20)]);
        assert!(f.acknowledge(3).is_err());
        assert_eq!(f.bytes, 30);
        f.acknowledge(1).unwrap();
        assert_eq!(f.bytes, 20);
        f.acknowledge(1).unwrap();
        assert_eq!(f.bytes, 20);
        f.acknowledge(2).unwrap();
        assert_eq!(f.bytes, 0);
        assert!(f.frames.is_empty());
    }
}

#[tauri::command]
pub async fn terminal_break(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let w = state.work()?;
    let s = w
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi ditutup"))?;
    match &s.backend {
        Backend::Serial(s) => s.send_break().await,
        _ => Err(ApiError::new(
            "invalid",
            "Break hanya tersedia untuk serial",
        )),
    }
}

#[tauri::command]
pub async fn terminal_sudo_respond(
    state: State<'_, Runtime>,
    session_id: String,
    approve: bool,
) -> ApiResult<()> {
    let w = state.work()?;
    let s = w
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi ditutup"))?;
    let Some(ref g_mtx) = s.sudo_guard else {
        return Ok(());
    };
    if !approve {
        g_mtx.lock().unwrap_or_else(|e| e.into_inner()).disarm();
        return Ok(());
    }
    let can_send = {
        let mut g = g_mtx.lock().unwrap_or_else(|e| e.into_inner());
        if g.awaiting_confirm() && g.prompt_still_waiting() {
            g.mark_filled();
            true
        } else {
            g.disarm();
            false
        }
    };
    if !can_send {
        return Err(ApiError::new(
            "expired",
            "Prompt sudo sudah tidak aktif atau waktu konfirmasi habis",
        ));
    }
    let Some(ref hid) = s.host_id else {
        return Ok(());
    };
    let pw = w
        .vault
        .hosts()
        .into_iter()
        .find(|h| &h.id == hid)
        .and_then(|h| h.password)
        .filter(|p| !p.is_empty())
        .ok_or_else(|| ApiError::new("missing", "Password host tidak tersedia di Vault"))?;
    match &s.backend {
        Backend::Ssh(ssh) => ssh
            .write_wait(format!("{pw}\r").into_bytes())
            .await
            .map_err(|e| w.error(e)),
        _ => Ok(()),
    }
}

/// Judul tab Agen AI (`agent:<id>`), atau None untuk jenis tab lain.
fn agent_label(kind: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        kind.strip_prefix("agent:")
            .and_then(crate::agent::launcher::label_of)
            .map(str::to_string)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = kind;
        None
    }
}
