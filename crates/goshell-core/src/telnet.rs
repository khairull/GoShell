//! RFC 854 NVT with bounded incremental negotiation, NAWS and terminal type.
use crate::{CoreError, ShellEvent};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::mpsc,
};
use tokio_util::sync::CancellationToken;
const IAC: u8 = 255;
#[derive(Default)]
pub struct Codec {
    state: u8,
    verb: u8,
    sub: Vec<u8>,
    local: [i8; 32],
    remote: [i8; 32],
    cols: u16,
    rows: u16,
}
fn frame(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &b in bytes {
        out.push(b);
        if b == IAC {
            out.push(b);
        }
    }
    out
}
impl Codec {
    pub fn new(cols: u32, rows: u32) -> Self {
        Self {
            cols: cols.clamp(1, 1000) as u16,
            rows: rows.clamp(1, 1000) as u16,
            ..Self::default()
        }
    }
    fn naws(&self) -> Vec<u8> {
        let mut r = vec![IAC, 250, 31];
        r.extend(frame(
            &[self.cols.to_be_bytes(), self.rows.to_be_bytes()].concat(),
        ));
        r.extend([IAC, 240]);
        r
    }
    pub fn resize(&mut self, cols: u32, rows: u32) -> Vec<u8> {
        self.cols = cols.clamp(1, 1000) as u16;
        self.rows = rows.clamp(1, 1000) as u16;
        if self.local[31] == 1 {
            self.naws()
        } else {
            vec![]
        }
    }
    pub fn encode(&self, data: &[u8]) -> Vec<u8> {
        let mut r = Vec::new();
        for (i, &b) in data.iter().enumerate() {
            r.push(b);
            if b == IAC {
                r.push(b);
            } else if b == 13 && self.local[0] != 1 && data.get(i + 1) != Some(&10) {
                r.push(10);
            }
        }
        r
    }
    pub fn decode(&mut self, data: &[u8]) -> Result<(Vec<u8>, Vec<u8>), CoreError> {
        let (mut out, mut reply) = (Vec::new(), Vec::new());
        for &b in data {
            match self.state {
                0 => {
                    if b == IAC {
                        self.state = 1;
                    } else {
                        out.push(b);
                    }
                }
                1 => match b {
                    IAC => {
                        out.push(IAC);
                        self.state = 0;
                    }
                    251..=254 => {
                        self.verb = b;
                        self.state = 2;
                    }
                    250 => {
                        self.sub.clear();
                        self.state = 3;
                    }
                    _ => self.state = 0,
                },
                2 => {
                    let supported = if self.verb == 253 {
                        matches!(b, 0 | 3 | 24 | 31)
                    } else {
                        matches!(b, 0 | 1 | 3)
                    };
                    let setting = if self.verb == 253 || self.verb == 254 {
                        &mut self.local
                    } else {
                        &mut self.remote
                    };
                    let slot = setting.get_mut(b as usize);
                    match self.verb {
                        251 | 253 => {
                            let next = if supported { 1 } else { -1 };
                            if slot.as_ref().is_none_or(|s| **s != next) {
                                reply.extend([
                                    IAC,
                                    if self.verb == 251 {
                                        if supported { 253 } else { 254 }
                                    } else if supported {
                                        251
                                    } else {
                                        252
                                    },
                                    b,
                                ]);
                                if let Some(slot) = slot {
                                    *slot = next;
                                }
                                if b == 31 && self.verb == 253 && supported {
                                    reply.extend(self.naws());
                                }
                            }
                        }
                        252 | 254 => {
                            if let Some(slot) = slot {
                                if *slot == 1 {
                                    reply.extend([
                                        IAC,
                                        if self.verb == 252 { 254 } else { 252 },
                                        b,
                                    ]);
                                }
                                *slot = 0;
                            }
                        }
                        _ => {}
                    }
                    self.state = 0;
                }
                3 => {
                    if b == IAC {
                        self.state = 4;
                    } else {
                        self.sub.push(b);
                    }
                }
                _ => {
                    if b == 240 {
                        if self.sub == [24, 1] && self.local[24] == 1 {
                            reply.extend([IAC, 250, 24, 0]);
                            reply.extend(b"xterm-256color");
                            reply.extend([IAC, 240]);
                        }
                        self.sub.clear();
                        self.state = 0;
                    } else if b == IAC {
                        self.sub.push(b);
                        self.state = 3;
                    } else {
                        self.sub.clear();
                        self.state = 0;
                    }
                }
            }
            if self.sub.len() > 4096 {
                return Err(CoreError::Invalid {
                    msg: "Negosiasi Telnet terlalu panjang".into(),
                });
            }
        }
        Ok((out, reply))
    }
}
enum Input {
    Data(Vec<u8>),
    Resize(u32, u32),
}
pub struct TelnetSession {
    input: mpsc::Sender<Input>,
    cancel: CancellationToken,
}
impl TelnetSession {
    pub async fn open(
        host: String,
        port: u16,
        cols: u32,
        rows: u32,
        echo: bool,
    ) -> Result<(Arc<Self>, mpsc::Receiver<ShellEvent>), CoreError> {
        crate::validate::check_hostname("Telnet", &host)?;
        if port == 0 {
            return Err(CoreError::Invalid {
                msg: "Port Telnet tidak valid".into(),
            });
        }
        let mut tcp = tokio::time::timeout(
            Duration::from_secs(15),
            tokio::net::TcpStream::connect((host.as_str(), port)),
        )
        .await
        .map_err(|_| CoreError::Ssh {
            msg: "Telnet tidak merespons".into(),
        })??;
        tcp.set_nodelay(true)?;
        let (input, mut commands) = mpsc::channel(64);
        let (out, events) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            let mut codec = Codec::new(cols, rows);
            let mut buf = vec![0; 32768];
            let result=async{
 loop{tokio::select!{_=stop.cancelled()=>break,cmd=commands.recv()=>match cmd{Some(Input::Data(data))=>{tokio::time::timeout(Duration::from_secs(10),tcp.write_all(&codec.encode(&data))).await.map_err(|_|CoreError::Ssh{msg:"Telnet tidak merespons input".into()})??;if echo{tokio::select!{_=stop.cancelled()=>break,r=out.send(ShellEvent::Data(data))=>if r.is_err(){break;}}}},Some(Input::Resize(c,r))=>{let data=codec.resize(c,r);tcp.write_all(&data).await?;},None=>break},
 n=tcp.read(&mut buf)=>{let n=n?;if n==0{break;}let(data,reply)=codec.decode(&buf[..n])?;if !reply.is_empty(){tokio::time::timeout(Duration::from_secs(10),tcp.write_all(&reply)).await.map_err(|_|CoreError::Ssh{msg:"Negosiasi Telnet habis waktu".into()})??;}if !data.is_empty(){tokio::select!{_=stop.cancelled()=>break,r=out.send(ShellEvent::Data(data))=>if r.is_err(){break;}}}}
 }}Ok::<(),CoreError>(())}.await;
            stop.cancel();
            let _ = tokio::time::timeout(
                Duration::from_secs(1),
                out.send(ShellEvent::Closed {
                    exit_code: None,
                    error: result.err().map(|e| e.to_string()),
                }),
            )
            .await;
        });
        Ok((Arc::new(Self { input, cancel }), events))
    }
    pub async fn write_wait(&self, data: Vec<u8>) -> Result<(), CoreError> {
        if data.len() > 65536 {
            return Err(CoreError::Invalid {
                msg: "Input terlalu besar".into(),
            });
        }
        if self.cancel.is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(CoreError::Cancelled),
            r = self.input.send(Input::Data(data)) => r.map_err(|_| CoreError::Cancelled),
        }
    }
    pub fn resize(&self, cols: u32, rows: u32) {
        let _ = self.input.try_send(Input::Resize(cols, rows));
    }
    pub fn close(&self) {
        self.cancel.cancel();
    }
}
impl Drop for TelnetSession {
    fn drop(&mut self) {
        self.close();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_negotiation_and_escaped_data() {
        let mut c = Codec::new(80, 24);
        let mut output = vec![];
        let mut replies = vec![];
        for b in [
            b'a', 255, 251, 1, 255, 253, 31, 255, 253, 24, 255, 250, 24, 1, 255, 240, 255, 255,
            b'b',
        ] {
            let (a, r) = c.decode(&[b]).unwrap();
            output.extend(a);
            replies.extend(r);
        }
        assert_eq!(output, [b'a', 255, b'b']);
        assert!(replies.windows(3).any(|s| s == [255, 253, 1]));
        assert!(replies.windows(3).any(|s| s == [255, 251, 31]));
        assert!(replies.windows(14).any(|s| s == b"xterm-256color"));
        assert_eq!(c.encode(b"x\r\xff"), b"x\r\n\xff\xff");
        assert!(!c.resize(255, 24).is_empty());
        assert!(c.decode(&[255, 250]).is_ok());
        assert!(c.decode(&vec![1; 4097]).is_err());
    }
    #[tokio::test]
    async fn loopback_input_output_resize_and_close() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            s.write_all(b"\xff\xfd\x1fbanner\r\n").await.unwrap();
            let mut b = vec![0; 256];
            let mut all = vec![];
            loop {
                let n = s.read(&mut b).await.unwrap();
                if n == 0 {
                    break;
                }
                all.extend_from_slice(&b[..n]);
                if all.windows(4).any(|x| x == b"test") {
                    s.write_all(b"accepted").await.unwrap();
                    break;
                }
            }
            all
        });
        let (t, mut events) = TelnetSession::open("127.0.0.1".into(), port, 80, 24, false)
            .await
            .unwrap();
        t.write_wait(b"test".to_vec()).await.unwrap();
        let mut out = vec![];
        tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(e) = events.recv().await {
                if let ShellEvent::Data(d) = e {
                    out.extend(d);
                }
                if out.windows(8).any(|x| x == b"accepted") {
                    break;
                }
            }
        })
        .await
        .unwrap();
        assert!(out.windows(6).any(|x| x == b"banner"));
        t.close();
        assert!(t.write_wait(vec![1]).await.is_err());
        assert!(server.await.unwrap().windows(4).any(|x| x == b"test"));
    }
}
