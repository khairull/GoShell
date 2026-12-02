//! Authenticated, encrypted terminal-output recordings. Input is never captured.
use crate::{CoreError, crypto};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
    time::Instant,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 5] = b"GSR\x01\0";
const MAX_FILE: u64 = 256 * 1024 * 1024;
const MAX_FRAME: usize = 65536;
fn error(message: impl Into<String>) -> CoreError {
    CoreError::Corrupt {
        msg: message.into(),
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingMeta {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    pub cols: u32,
    pub rows: u32,
}
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RecordingFrame {
    Output { at: u64, data: Vec<u8> },
    Resize { at: u64, cols: u32, rows: u32 },
    End { at: u64, error: Option<String> },
}
pub struct RecordingWriter {
    file: File,
    key: Zeroizing<[u8; 32]>,
    header: Vec<u8>,
    seq: u64,
    size: u64,
    start: Instant,
    closed: bool,
}
impl RecordingWriter {
    pub fn create(path: &Path, key: [u8; 32], meta: RecordingMeta) -> Result<Self, CoreError> {
        let id = uuid::Uuid::parse_str(&meta.id).map_err(|_| error("ID rekaman tidak valid"))?;
        let mut header = MAGIC.to_vec();
        header.extend_from_slice(id.as_bytes());
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&header)?;
        let mut writer = Self {
            file,
            key: Zeroizing::new(key),
            header,
            seq: 0,
            size: 21,
            start: Instant::now(),
            closed: false,
        };
        writer.frame(
            0,
            0,
            &serde_json::to_vec(&meta).map_err(|e| error(e.to_string()))?,
        )?;
        Ok(writer)
    }
    fn frame(&mut self, kind: u8, at: u64, payload: &[u8]) -> Result<(), CoreError> {
        if self.closed {
            return Err(error("Rekaman telah ditutup"));
        }
        if payload.len() > MAX_FRAME - 64 {
            return Err(error("Frame rekaman terlalu besar"));
        }
        let mut plain = vec![kind];
        plain.extend_from_slice(&at.to_le_bytes());
        plain.extend_from_slice(payload);
        let mut aad = self.header.clone();
        aad.extend_from_slice(&self.seq.to_le_bytes());
        let blob = crypto::seal_with_aad(&self.key, &aad, &plain);
        if self.size + blob.len() as u64 + 4 > MAX_FILE {
            return Err(error("Batas rekaman 256 MiB tercapai"));
        }
        self.file.write_all(&(blob.len() as u32).to_le_bytes())?;
        self.file.write_all(&blob)?;
        self.size += blob.len() as u64 + 4;
        self.seq += 1;
        Ok(())
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    pub fn output(&mut self, data: &[u8]) -> Result<(), CoreError> {
        if self.size + data.len() as u64 + 4096 > MAX_FILE {
            return Err(error("Batas rekaman 256 MiB tercapai"));
        }
        for chunk in data.chunks(32768) {
            self.frame(1, self.start.elapsed().as_millis() as u64, chunk)?;
        }
        Ok(())
    }
    pub fn resize(&mut self, cols: u32, rows: u32) -> Result<(), CoreError> {
        let mut bytes = cols.to_le_bytes().to_vec();
        bytes.extend_from_slice(&rows.to_le_bytes());
        self.frame(2, self.start.elapsed().as_millis() as u64, &bytes)
    }
    pub fn finish(&mut self, reason: Option<String>) -> Result<(), CoreError> {
        if self.closed {
            return Ok(());
        }
        let payload = serde_json::to_vec(&reason).map_err(|e| error(e.to_string()))?;
        self.frame(3, self.start.elapsed().as_millis() as u64, &payload)?;
        self.file.sync_all()?;
        self.closed = true;
        Ok(())
    }
}
impl Drop for RecordingWriter {
    fn drop(&mut self) {
        let _ = self.finish(Some("Rekaman ditutup saat sesi berakhir".into()));
    }
}

pub struct RecordingReader {
    file: File,
    key: Zeroizing<[u8; 32]>,
    header: Vec<u8>,
    seq: u64,
    ended: bool,
    failed: bool,
    pub meta: RecordingMeta,
}
impl RecordingReader {
    pub fn open(path: &Path, key: [u8; 32]) -> Result<Self, CoreError> {
        if std::fs::symlink_metadata(path)?.file_type().is_symlink() {
            return Err(error("Symlink rekaman tidak diizinkan"));
        }
        let mut file = File::open(path)?;
        if file.metadata()?.len() > MAX_FILE {
            return Err(error("Rekaman terlalu besar"));
        }
        let mut header = vec![0; 21];
        file.read_exact(&mut header)?;
        if &header[..5] != MAGIC {
            return Err(error("Format rekaman tidak dikenali"));
        }
        let mut reader = Self {
            file,
            key: Zeroizing::new(key),
            header,
            seq: 0,
            ended: false,
            failed: false,
            meta: RecordingMeta {
                id: String::new(),
                title: String::new(),
                started_at: 0,
                cols: 80,
                rows: 24,
            },
        };
        let (kind, _, bytes) = reader.raw()?;
        if kind != 0 {
            return Err(error("Metadata rekaman tidak ditemukan"));
        }
        reader.meta =
            serde_json::from_slice(&bytes).map_err(|_| error("Metadata rekaman tidak valid"))?;
        if uuid::Uuid::parse_str(&reader.meta.id)
            .ok()
            .map(|id| id.as_bytes().to_vec())
            != Some(reader.header[5..].to_vec())
        {
            return Err(error("ID rekaman tidak cocok"));
        }
        Ok(reader)
    }
    fn raw(&mut self) -> Result<(u8, u64, Vec<u8>), CoreError> {
        let mut length = [0; 4];
        self.file
            .read_exact(&mut length)
            .map_err(|_| error("Rekaman belum selesai atau terpotong"))?;
        let length = u32::from_le_bytes(length) as usize;
        if !(49..=MAX_FRAME).contains(&length) {
            return Err(error("Panjang frame rekaman tidak valid"));
        }
        let mut blob = vec![0; length];
        self.file.read_exact(&mut blob)?;
        let mut aad = self.header.clone();
        aad.extend_from_slice(&self.seq.to_le_bytes());
        let plain = crypto::open_with_aad(&self.key, &aad, &blob)
            .ok_or_else(|| error("Integritas rekaman gagal atau vault berbeda"))?;
        if plain.len() < 9 {
            return Err(error("Frame rekaman tidak valid"));
        }
        self.seq += 1;
        Ok((
            plain[0],
            u64::from_le_bytes(plain[1..9].try_into().unwrap()),
            plain[9..].to_vec(),
        ))
    }
    pub fn next(&mut self) -> Result<Option<RecordingFrame>, CoreError> {
        if self.failed {
            return Err(error("Integritas rekaman sebelumnya gagal"));
        }
        let result = self.next_inner();
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn next_inner(&mut self) -> Result<Option<RecordingFrame>, CoreError> {
        if self.ended {
            return Ok(None);
        }
        let (kind, at, bytes) = self.raw()?;
        Ok(Some(match kind {
            1 => RecordingFrame::Output { at, data: bytes },
            2 if bytes.len() == 8 => RecordingFrame::Resize {
                at,
                cols: u32::from_le_bytes(bytes[..4].try_into().unwrap()),
                rows: u32::from_le_bytes(bytes[4..].try_into().unwrap()),
            },
            3 => {
                let error = serde_json::from_slice(&bytes)
                    .map_err(|_| error("Footer rekaman tidak valid"))?;
                let mut extra = [0];
                if self.file.read(&mut extra)? != 0 {
                    return Err(crate::recording::error(
                        "Data tambahan setelah akhir rekaman",
                    ));
                }
                self.ended = true;
                RecordingFrame::End { at, error }
            }
            _ => return Err(error("Tipe frame rekaman tidak valid")),
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn file() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("goshell-record-{}.gsr", uuid::Uuid::new_v4()))
    }
    #[test]
    fn encrypted_roundtrip_tamper_and_incomplete() {
        let path = file();
        let meta = RecordingMeta {
            id: uuid::Uuid::new_v4().to_string(),
            title: "dummy host".into(),
            started_at: 1,
            cols: 80,
            rows: 24,
        };
        let mut w = RecordingWriter::create(&path, [7; 32], meta).unwrap();
        w.output(b"secret-looking-output").unwrap();
        w.resize(100, 40).unwrap();
        w.finish(None).unwrap();
        drop(w);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(6).any(|s| s == b"secret"));
        assert!(RecordingReader::open(&path, [8; 32]).is_err());
        let mut r = RecordingReader::open(&path, [7; 32]).unwrap();
        assert!(
            matches!(r.next().unwrap(),Some(RecordingFrame::Output{data,..}) if data==b"secret-looking-output")
        );
        assert!(matches!(
            r.next().unwrap(),
            Some(RecordingFrame::Resize {
                cols: 100,
                rows: 40,
                ..
            })
        ));
        assert!(matches!(
            r.next().unwrap(),
            Some(RecordingFrame::End { error: None, .. })
        ));
        assert!(r.next().unwrap().is_none());
        drop(r);
        let mut bad = bytes.clone();
        let n = bad.len() - 1;
        bad[n] ^= 1;
        std::fs::write(&path, &bad).unwrap();
        let mut r = RecordingReader::open(&path, [7; 32]).unwrap();
        while matches!(
            r.next(),
            Ok(Some(
                RecordingFrame::Output { .. } | RecordingFrame::Resize { .. }
            ))
        ) {}
        assert!(r.next().is_err());
        drop(r);
        std::fs::write(&path, &bytes[..bytes.len() - 4]).unwrap();
        let mut r = RecordingReader::open(&path, [7; 32]).unwrap();
        assert!(r.next().is_ok());
        assert!(r.next().is_ok());
        assert!(r.next().is_err());
        drop(r);
        std::fs::remove_file(path).unwrap();
    }
}
