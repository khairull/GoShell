//! Native SSH terminal with bounded queues and cancellation independent of input pressure.
use crate::{CoreError, EnvVar, SshTarget, ssh};
use russh::ChannelMsg;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub trait ShellListener: Send + Sync {
    fn on_data(&self, data: Vec<u8>);
    fn on_closed(&self, exit_code: Option<u32>, error: Option<String>);
}

#[derive(Debug, Clone)]
pub struct ShellOptions {
    pub term: String,
    pub cols: u32,
    pub rows: u32,
    pub env: Vec<EnvVar>,
}

#[derive(Debug)]
pub enum ShellEvent {
    Data(Vec<u8>),
    Closed {
        exit_code: Option<u32>,
        error: Option<String>,
    },
}

enum Cmd {
    Data(Vec<u8>),
    Resize(u32, u32),
}

pub struct ShellSession {
    tx: mpsc::Sender<Cmd>,
    cancel: CancellationToken,
    target: String,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Drop for ShellSession {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

fn valid_env_name(n: &str) -> bool {
    !n.is_empty()
        && !n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn ssh_err(e: impl std::fmt::Display) -> CoreError {
    CoreError::Ssh { msg: e.to_string() }
}

impl ShellSession {
    pub async fn open(
        target: SshTarget,
        options: ShellOptions,
        listener: Arc<dyn ShellListener>,
    ) -> Result<Arc<Self>, CoreError> {
        let (session, mut events) = Self::open_stream(target, options).await?;
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    ShellEvent::Data(bytes) => listener.on_data(bytes),
                    ShellEvent::Closed { exit_code, error } => {
                        listener.on_closed(exit_code, error);
                        return;
                    }
                }
            }
            listener.on_closed(None, None);
        });
        Ok(session)
    }

    pub async fn open_stream(
        target: SshTarget,
        options: ShellOptions,
    ) -> Result<(Arc<Self>, mpsc::Receiver<ShellEvent>), CoreError> {
        let term = if options.term.trim().is_empty() {
            "xterm-256color".into()
        } else {
            options.term.clone()
        };
        if !term
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            return Err(CoreError::Invalid {
                msg: "nilai TERM tidak valid".into(),
            });
        }
        let label = format!("{}@{}:{}", target.username, target.hostname, target.port);
        struct Scope(Option<Arc<crate::ForwardingOptions>>);
        impl Drop for Scope {
            fn drop(&mut self) {
                if let Some(f) = &self.0 {
                    f.cancel.cancel();
                }
            }
        }
        let forward_scope = Scope(target.forwarding.clone());
        let handle = ssh::connect(&target).await?;
        let mut ch = handle.channel_open_session().await.map_err(ssh_err)?;
        ch.request_pty(
            true,
            &term,
            options.cols.clamp(1, 1000),
            options.rows.clamp(1, 1000),
            0,
            0,
            &[],
        )
        .await
        .map_err(ssh_err)?;
        // Wait for the PTY reply; otherwise applications may silently run without terminal semantics.
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                match ch.wait().await {
                    Some(ChannelMsg::Success) => return Ok(()),
                    Some(ChannelMsg::Failure) | Some(ChannelMsg::Close) | None => {
                        return Err(ssh_err("server menolak PTY"));
                    }
                    _ => {}
                }
            }
        })
        .await
        .map_err(|_| ssh_err("server tidak menjawab permintaan PTY"))??;
        if let Some(f) = &target.forwarding {
            if f.agent {
                let _probe = crate::forwarding_client::open_agent().await?;
                ch.agent_forward(true).await.map_err(ssh_err)?;
                wait_forward_reply(&mut ch, "agent").await?;
            }
            if f.x11.is_some() {
                ch.request_x11(true, false, "MIT-MAGIC-COOKIE-1", f.fake_hex(), 0)
                    .await
                    .map_err(ssh_err)?;
                wait_forward_reply(&mut ch, "X11").await?;
            }
        }
        for e in options
            .env
            .iter()
            .filter(|e| valid_env_name(&e.name) && !e.value.chars().any(char::is_control))
        {
            let _ = ch.set_env(false, e.name.clone(), e.value.clone()).await;
        }
        ch.request_shell(true).await.map_err(ssh_err)?;
        crate::audit::record(
            "ssh.session.start",
            &label,
            &format!("pty {term} {}x{}", options.cols, options.rows),
            true,
        );
        let (tx, mut rx) = mpsc::channel::<Cmd>(64);
        let (out, events) = mpsc::channel(8);
        let cancel = target
            .forwarding
            .as_ref()
            .map(|f| f.cancel.clone())
            .unwrap_or_default();
        let stop = cancel.clone();
        let audit_label = label.clone();
        let task = tokio::spawn(async move {
            let _forward_scope = forward_scope;
            let _handle = handle;
            let (mut reader, writer) = ch.split();
            let writer = Arc::new(writer);
            let input_writer = writer.clone();
            let input_stop = stop.child_token();
            let writer_stop = input_stop.clone();
            let (fail_tx, mut fail_rx) = mpsc::channel(1);
            let mut input_task = tokio::spawn(async move {
                loop {
                    let cmd = tokio::select! { _ = writer_stop.cancelled() => break, cmd = rx.recv() => cmd };
                    let result = match cmd {
                        Some(Cmd::Data(data)) => tokio::select! {
                            _ = writer_stop.cancelled() => break,
                            r = input_writer.data(&data[..]) => r,
                        },
                        Some(Cmd::Resize(c, r)) => input_writer.window_change(c, r, 0, 0).await,
                        None => break,
                    };
                    if let Err(e) = result {
                        let _ = fail_tx.send(e.to_string()).await;
                        break;
                    }
                }
            });
            let mut exit_code = None;
            let mut error = None;
            'session: loop {
                tokio::select! {
                    _ = stop.cancelled() => break,
                    failed = fail_rx.recv() => { error = failed; break; },
                    msg = reader.wait() => match msg {
                        Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                            for chunk in data.chunks(32 * 1024) {
                                tokio::select! {
                                    _ = stop.cancelled() => break 'session,
                                    r = out.send(ShellEvent::Data(chunk.to_vec())) => if r.is_err() { break 'session; },
                                }
                            }
                        }
                        Some(ChannelMsg::ExitStatus { exit_status }) => exit_code = Some(exit_status),
                        Some(ChannelMsg::Failure) => { error = Some("server menolak membuka shell".into()); break; }
                        Some(ChannelMsg::Close) | None => break,
                        _ => {}
                    }
                }
            }
            input_stop.cancel();
            if tokio::time::timeout(std::time::Duration::from_secs(1), &mut input_task)
                .await
                .is_err()
            {
                input_task.abort();
            }
            let _ = tokio::time::timeout(std::time::Duration::from_secs(2), async {
                let _ = writer.eof().await;
                let _ = writer.close().await;
            })
            .await;
            crate::audit::record(
                "ssh.session.end",
                &audit_label,
                error.as_deref().unwrap_or(""),
                error.is_none(),
            );
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(1),
                out.send(ShellEvent::Closed { exit_code, error }),
            )
            .await;
        });
        Ok((
            Arc::new(Self {
                tx,
                cancel,
                target: label,
                task: Mutex::new(Some(task)),
            }),
            events,
        ))
    }

    pub fn write(&self, data: Vec<u8>) -> Result<(), CoreError> {
        if data.len() > 64 * 1024 {
            return Err(ssh_err("input melebihi batas 64 KiB"));
        }
        self.tx
            .try_send(Cmd::Data(data))
            .map_err(|_| ssh_err("sesi tertutup atau antrean input penuh"))
    }
    pub fn resize(&self, cols: u32, rows: u32) {
        let _ = self
            .tx
            .try_send(Cmd::Resize(cols.clamp(1, 1000), rows.clamp(1, 1000)));
    }
    pub async fn write_wait(&self, data: Vec<u8>) -> Result<(), CoreError> {
        if data.len() > 64 * 1024 {
            return Err(ssh_err("input melebihi batas 64 KiB"));
        }
        tokio::select! {
            _ = self.cancel.cancelled() => Err(ssh_err("sesi sudah ditutup")),
            result = self.tx.send(Cmd::Data(data)) => result.map_err(|_| ssh_err("sesi sudah ditutup")),
        }
    }
    pub fn disconnect(&self) {
        self.cancel.cancel();
    }
    pub fn is_open(&self) -> bool {
        !self.cancel.is_cancelled()
            && self
                .task
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|t| !t.is_finished())
    }
    pub fn target(&self) -> String {
        self.target.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nama_env() {
        assert!(valid_env_name("LANG"));
        assert!(valid_env_name("LC_ALL"));
        for n in ["1X", "A B", "A=B", ""] {
            assert!(!valid_env_name(n));
        }
    }
}

async fn wait_forward_reply(
    ch: &mut russh::Channel<russh::client::Msg>,
    name: &str,
) -> Result<(), CoreError> {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            match ch.wait().await {
                Some(ChannelMsg::Success) => return Ok(()),
                Some(ChannelMsg::Failure) | Some(ChannelMsg::Close) | None => {
                    return Err(ssh_err(format!("Server menolak forwarding {name}")));
                }
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| ssh_err(format!("Forwarding {name} habis waktu")))?
}
