use crate::{
    sessions::TerminalEntry,
    state::{ApiError, ApiResult, Runtime},
};
use goshell_core::{RecordingFrame, RecordingMeta, RecordingReader, RecordingWriter};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, atomic::Ordering},
};
use tauri::State;
use zeroize::Zeroizing;

pub struct ActiveRecording {
    pub id: String,
    pub writer: Mutex<RecordingWriter>,
}
// Stateful across output frames, which may split a CSI/OSC sequence or UTF-8 text.
#[derive(Default)]
struct PlainText {
    state: u8,
}
impl PlainText {
    fn filter(&mut self, input: &[u8]) -> Vec<u8> {
        let mut output = Vec::new();
        for &b in input {
            match self.state {
                0 => match b {
                    0x1b => self.state = 1,
                    b'\t' | b'\r' | b'\n' => output.push(b),
                    0..=31 | 127 => {}
                    _ => output.push(b),
                },
                1 => match b {
                    b'[' => self.state = 2,
                    b']' => self.state = 3,
                    b'P' | b'^' | b'_' => self.state = 5,
                    0x20..=0x2f => self.state = 6,
                    _ => self.state = 0,
                },
                2 => {
                    if (0x40..=0x7e).contains(&b) {
                        self.state = 0;
                    }
                }
                3 | 5 => {
                    if b == 7 && self.state == 3 {
                        self.state = 0;
                    } else if b == 0x1b {
                        self.state = if self.state == 3 { 4 } else { 7 };
                    }
                }
                4 | 7 => {
                    if b == b'\\' {
                        self.state = 0;
                    } else {
                        self.state = if self.state == 4 { 3 } else { 5 };
                    }
                }
                _ => {
                    if (0x30..=0x7e).contains(&b) {
                        self.state = 0;
                    }
                }
            }
        }
        output
    }
}
fn directory(state: &Runtime) -> PathBuf {
    state.data_dir.join("recordings")
}
fn path(state: &Runtime, id: &str) -> ApiResult<PathBuf> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(ApiError::new("invalid", "ID rekaman tidak valid"));
    }
    Ok(directory(state).join(format!("{id}.gsr")))
}
fn key(vault: &goshell_core::Vault) -> ApiResult<[u8; 32]> {
    let bytes = Zeroizing::new(
        vault
            .recording_key()
            .map_err(|e| ApiError::new("recording", e.to_string()))?,
    );
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| ApiError::new("recording", "Kunci rekaman tidak valid"))
}
pub async fn capture(entry: &TerminalEntry, data: &[u8]) -> ApiResult<()> {
    let recording = entry.recording.lock().unwrap().clone();
    let Some(r) = recording else { return Ok(()) };
    let bytes = data.to_vec();
    let result = tokio::task::spawn_blocking(move || {
        let mut writer = r.writer.lock().unwrap();
        if writer.is_closed() {
            Ok(())
        } else {
            writer.output(&bytes)
        }
    })
    .await
    .map_err(|_| ApiError::new("recording", "Penulis rekaman terhenti"))?;
    result.map_err(|e| ApiError::new("recording", e.to_string()))
}
pub fn finish(entry: &TerminalEntry, reason: Option<String>) {
    if let Some(r) = entry.recording.lock().unwrap().take() {
        tauri::async_runtime::spawn_blocking(move || {
            let _ = r.writer.lock().unwrap().finish(reason);
        });
    }
}
#[tauri::command]
pub async fn recording_start(state: State<'_, Runtime>, session_id: String) -> ApiResult<String> {
    let w = state.work()?;
    let entry = w
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi telah ditutup"))?;
    let id = uuid::Uuid::new_v4().to_string();
    let target = path(&state, &id)?;
    std::fs::create_dir_all(directory(&state))?;
    let cipher = key(&w.vault)?;
    let meta = RecordingMeta {
        id: id.clone(),
        title: entry.title.clone(),
        started_at: goshell_core::now_ms(),
        cols: entry.cols.load(Ordering::Relaxed),
        rows: entry.rows.load(Ordering::Relaxed),
    };
    let writer =
        tokio::task::spawn_blocking(move || RecordingWriter::create(&target, cipher, meta))
            .await
            .map_err(|_| ApiError::new("task", "Gagal memulai rekaman"))?
            .map_err(|e| w.error(e))?;
    let mut active = entry.recording.lock().unwrap();
    if active.is_some() || !entry.is_open() || w.check().is_err() {
        drop(writer);
        let _ = std::fs::remove_file(path(&state, &id)?);
        return Err(ApiError::new(
            "busy",
            "Rekaman sudah aktif atau sesi ditutup",
        ));
    }
    *active = Some(Arc::new(ActiveRecording {
        id: id.clone(),
        writer: Mutex::new(writer),
    }));
    w.vault.audit(
        "recording.start".into(),
        entry.title.clone(),
        "Hanya output terminal".into(),
        true,
    );
    Ok(id)
}
#[tauri::command]
pub async fn recording_stop(state: State<'_, Runtime>, session_id: String) -> ApiResult<()> {
    let w = state.work()?;
    let entry = w
        .terminals
        .lock()
        .unwrap()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Sesi telah ditutup"))?;
    let active = entry.recording.lock().unwrap().take();
    if let Some(r) = active {
        tokio::task::spawn_blocking(move || r.writer.lock().unwrap().finish(None))
            .await
            .map_err(|_| ApiError::new("task", "Gagal menyelesaikan rekaman"))?
            .map_err(|e| w.error(e))?;
    }
    Ok(())
}
#[tauri::command]
pub async fn recordings_list(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    let w = state.work()?;
    let directory = directory(&state);
    let cipher = key(&w.vault)?;
    let running = w
        .terminals
        .lock()
        .unwrap()
        .values()
        .filter_map(|e| e.recording.lock().unwrap().as_ref().map(|r| r.id.clone()))
        .collect::<Vec<_>>();
    tokio::task::spawn_blocking(move||{
        let mut result=Vec::new();if !directory.is_dir(){return Ok(result);}
        for entry in std::fs::read_dir(directory)?.take(2000){let e=entry?;if e.path().extension().is_none_or(|s|s!="gsr"){continue;}
            let Some(id)=e.path().file_stem().map(|s|s.to_string_lossy().into_owned()) else{continue};if uuid::Uuid::parse_str(&id).is_err(){continue;}
            if let Ok(r)=RecordingReader::open(&e.path(),cipher){result.push(json!({"meta":r.meta,"bytes":e.metadata()?.len(),"active":running.contains(&id)}));}
        }result.sort_by(|a,b|b["meta"]["startedAt"].as_i64().cmp(&a["meta"]["startedAt"].as_i64()));Ok::<_,ApiError>(result)
    }).await.map_err(|_|ApiError::new("task","Daftar rekaman gagal"))?
}
#[tauri::command]
pub async fn recording_open(state: State<'_, Runtime>, id: String) -> ApiResult<Value> {
    let w = state.work()?;
    let target = path(&state, &id)?;
    let cipher = key(&w.vault)?;
    let reader = tokio::task::spawn_blocking(move || RecordingReader::open(&target, cipher))
        .await
        .map_err(|_| ApiError::new("task", "Rekaman gagal dibuka"))?
        .map_err(|e| w.error(e))?;
    w.check()?;
    let playback = uuid::Uuid::new_v4().to_string();
    let meta = reader.meta.clone();
    let mut map = w.playbacks.lock().unwrap();
    if map.len() >= 8 {
        return Err(ApiError::new("limit", "Maksimal 8 pemutar rekaman"));
    }
    map.insert(playback.clone(), Arc::new(Mutex::new(reader)));
    Ok(json!({"id":playback,"meta":meta}))
}
#[tauri::command]
pub async fn recording_next(
    state: State<'_, Runtime>,
    playback_id: String,
) -> ApiResult<Vec<RecordingFrame>> {
    let w = state.work()?;
    let reader = w
        .playbacks
        .lock()
        .unwrap()
        .get(&playback_id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Pemutar telah ditutup"))?;
    tokio::task::spawn_blocking(move || {
        let mut r = reader.lock().unwrap();
        let mut frames = Vec::new();
        let mut bytes = 0;
        while frames.len() < 128 && bytes < 256 * 1024 {
            match r.next() {
                Ok(Some(frame)) => {
                    bytes += match &frame {
                        RecordingFrame::Output { data, .. } => data.len(),
                        _ => 64,
                    };
                    frames.push(frame)
                }
                Ok(None) => break,
                Err(e) => return Err(ApiError::new("recording", e.to_string())),
            }
        }
        Ok(frames)
    })
    .await
    .map_err(|_| ApiError::new("task", "Pemutaran gagal"))?
}
#[tauri::command]
pub fn recording_close(state: State<'_, Runtime>, playback_id: String) -> ApiResult<()> {
    state.work()?.playbacks.lock().unwrap().remove(&playback_id);
    Ok(())
}
#[tauri::command]
pub fn recording_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    if w.terminals.lock().unwrap().values().any(|e| {
        e.recording
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.id == id)
    }) {
        return Err(ApiError::new("busy", "Hentikan rekaman terlebih dahulu"));
    }
    std::fs::remove_file(path(&state, &id)?)?;
    w.vault
        .audit("recording.delete".into(), id, "".into(), true);
    Ok(())
}
#[tauri::command]
pub async fn recording_export(state: State<'_, Runtime>, id: String) -> ApiResult<bool> {
    let w = state.work()?;
    let target = path(&state, &id)?;
    let cipher = key(&w.vault)?;
    let Some(out) = rfd::AsyncFileDialog::new()
        .set_title("Ekspor rekaman sebagai teks tanpa enkripsi")
        .set_file_name("goshell-recording.txt")
        .save_file()
        .await
    else {
        return Ok(false);
    };
    w.check()?;
    let chosen = out.path();
    let parent = std::fs::canonicalize(
        chosen
            .parent()
            .ok_or_else(|| ApiError::new("invalid", "Folder tujuan tidak valid"))?,
    )?;
    let destination = parent.join(
        chosen
            .file_name()
            .ok_or_else(|| ApiError::new("invalid", "Nama berkas tidak valid"))?,
    );
    if destination.starts_with(std::fs::canonicalize(&state.data_dir)?) {
        return Err(ApiError::new(
            "invalid",
            "Pilih lokasi di luar data aplikasi",
        ));
    }
    tokio::task::spawn_blocking(move || {
        let mut reader = RecordingReader::open(&target, cipher).map_err(|e| w.error(e))?;
        let tmp = destination.with_extension(format!("{}.part", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut out = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp)?;
            use std::io::Write;
            let mut plain = PlainText::default();
            while let Some(frame) = reader.next().map_err(|e| w.error(e))? {
                w.check()?;
                if let RecordingFrame::Output { data, .. } = frame {
                    out.write_all(&plain.filter(&data))?;
                }
            }
            out.sync_all()?;
            drop(out);
            std::fs::rename(&tmp, &destination)?;
            Ok::<_, ApiError>(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        result.map(|_| true)
    })
    .await
    .map_err(|_| ApiError::new("task", "Ekspor gagal"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_export_strips_controls_across_frames() {
        let mut p = PlainText::default();
        let mut out = p.filter(b"\x1b[31mred\x1b[0m\r\n\x1b]52;c;");
        out.extend(p.filter(b"secret\x1b"));
        out.extend(p.filter(b"\\ok\x1bPignored"));
        out.extend(p.filter(b"\x1b\\\x1b(B\ttext\x07"));
        assert_eq!(out, b"red\r\nok\ttext");
    }
}
