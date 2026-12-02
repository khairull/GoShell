use crate::state::{ApiError, ApiResult, Runtime};
use goshell_core::{ForwardKind, PortForward};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tauri::State;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

#[tauri::command]
pub fn forwards_list(state: State<'_, Runtime>) -> ApiResult<Value> {
    let w = state.work()?;
    let running = w
        .forwards
        .lock()
        .unwrap()
        .keys()
        .cloned()
        .collect::<Vec<_>>();
    Ok(json!({"rules":w.vault.forwards(),"running":running}))
}
#[tauri::command]
pub fn forward_save(state: State<'_, Runtime>, mut rule: PortForward) -> ApiResult<PortForward> {
    let w = state.work()?;
    w.target(&rule.host_id)?;
    if rule.bind_port == 0
        || (rule.kind != ForwardKind::Dynamic
            && (rule.dest_port == 0 || rule.dest_host.trim().is_empty()))
    {
        return Err(ApiError::new(
            "invalid",
            "Alamat dan port tujuan wajib diisi",
        ));
    }
    // A proxy that can access every SSH destination must never be exposed accidentally.
    if rule.bind_address != "127.0.0.1" && rule.bind_address != "::1" {
        return Err(ApiError::new(
            "invalid",
            "Listener dibatasi ke 127.0.0.1 atau ::1",
        ));
    }
    if rule.label.len() > 128 || rule.dest_host.len() > 253 {
        return Err(ApiError::new("invalid", "Nama/alamat terlalu panjang"));
    }
    rule.deleted = false;
    w.vault.upsert_forward(rule).map_err(|e| w.error(e))
}
#[tauri::command]
pub fn forward_stop(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    if let Some(c) = w.forwards.lock().unwrap().remove(&id) {
        c.cancel();
    }
    w.vault.audit("forward.stop".into(), id, "".into(), true);
    Ok(())
}
#[tauri::command]
pub fn forward_delete(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    forward_stop(state.clone(), id.clone())?;
    let w = state.work()?;
    w.vault.delete_forward(id).map_err(|e| w.error(e))
}
#[tauri::command]
pub async fn forward_start(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let rule = w
        .vault
        .forwards()
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| ApiError::new("not_found", "Aturan tidak ditemukan"))?;
    let target = w.target(&rule.host_id)?;
    let cancel = Arc::new(w.cancel.child_token());
    {
        let mut map = w.forwards.lock().unwrap();
        if map.contains_key(&id) {
            return Err(ApiError::new("running", "Tunnel sudah berjalan"));
        }
        map.insert(id.clone(), cancel.clone());
    }
    let operation = async {
        if rule.kind == ForwardKind::Remote {
            let route = (
                rule.bind_address.clone(),
                rule.bind_port,
                rule.dest_host.clone(),
                rule.dest_port,
                cancel.as_ref().clone(),
            );
            let h = goshell_core::ssh::connect_remote(&target, route)
                .await
                .map_err(|e| w.error(e))?;
            h.tcpip_forward(rule.bind_address.clone(), u32::from(rule.bind_port))
                .await
                .map_err(|e| ApiError::new("forward", e.to_string()))?;
            let c = cancel.clone();
            let weak = Arc::downgrade(&w);
            let task_id = id.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::select! {_=c.cancelled()=>break,_=tokio::time::sleep(Duration::from_secs(1))=>if h.is_closed(){break;}}
                }
                c.cancel();
                let _ = h
                    .disconnect(
                        goshell_core::ssh::disconnect_reason(),
                        "Tunnel ditutup",
                        "en",
                    )
                    .await;
                if let Some(w) = weak.upgrade() {
                    let mut running = w.forwards.lock().unwrap();
                    if running
                        .get(&task_id)
                        .is_some_and(|current| Arc::ptr_eq(current, &c))
                    {
                        running.remove(&task_id);
                    }
                }
            });
        } else {
            let listener = TcpListener::bind((rule.bind_address.as_str(), rule.bind_port)).await?;
            let h = Arc::new(
                goshell_core::ssh::connect(&target)
                    .await
                    .map_err(|e| w.error(e))?,
            );
            let c = cancel.clone();
            let weak = Arc::downgrade(&w);
            let task_id = id.clone();
            tauri::async_runtime::spawn(async move {
                let permits = Arc::new(tokio::sync::Semaphore::new(64));
                loop {
                    let accepted = tokio::select! {_=c.cancelled()=>break,_=tokio::time::sleep(Duration::from_secs(1))=>{if h.is_closed(){break;}continue;},r=listener.accept()=>r};
                    let Ok((mut tcp, peer)) = accepted else { break };
                    let Ok(permit) = permits.clone().try_acquire_owned() else {
                        continue;
                    };
                    let connection = h.clone();
                    let r = rule.clone();
                    let child = c.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        tokio::select! {_=child.cancelled()=>{},_=async {
                            let destination=if r.kind==ForwardKind::Dynamic {match tokio::time::timeout(Duration::from_secs(10),socks_destination(&mut tcp)).await{Ok(Ok(d))=>d,_=>return}}else{(r.dest_host,r.dest_port)};
                            let result=tokio::time::timeout(Duration::from_secs(20),connection.channel_open_direct_tcpip(destination.0,u32::from(destination.1),peer.ip().to_string(),u32::from(peer.port()))).await;
                            match result {Ok(Ok(ch))=>{
                                if r.kind==ForwardKind::Dynamic && tcp.write_all(&[5,0,0,1,0,0,0,0,0,0]).await.is_err(){return;}
                                let mut stream=ch.into_stream();let _=tokio::io::copy_bidirectional(&mut tcp,&mut stream).await;
                            },_=>{if r.kind==ForwardKind::Dynamic {let _=tcp.write_all(&[5,5,0,1,0,0,0,0,0,0]).await;}}}
                        }=>{}}
                    });
                    if h.is_closed() {
                        break;
                    }
                }
                c.cancel();
                if let Some(w) = weak.upgrade() {
                    w.forwards.lock().unwrap().remove(&task_id);
                }
            });
        }
        Ok::<_, ApiError>(())
    };
    let result = tokio::select! {_=cancel.cancelled()=>Err(ApiError::new("cancelled","Tunnel dibatalkan")),r=tokio::time::timeout(Duration::from_secs(240),operation)=>r.unwrap_or_else(|_|Err(ApiError::new("timeout","Waktu koneksi tunnel habis")))};
    if result.is_err() {
        cancel.cancel();
        let mut running = w.forwards.lock().unwrap();
        if running
            .get(&id)
            .is_some_and(|current| Arc::ptr_eq(current, &cancel))
        {
            running.remove(&id);
        }
    }
    w.vault
        .audit("forward.start".into(), id, "".into(), result.is_ok());
    result
}

async fn socks_destination(tcp: &mut TcpStream) -> std::io::Result<(String, u16)> {
    use std::io::{Error, ErrorKind};
    let invalid = || Error::new(ErrorKind::InvalidData, "SOCKS5 CONNECT diperlukan");
    if tcp.read_u8().await? != 5 {
        return Err(invalid());
    }
    let n = tcp.read_u8().await?;
    if n == 0 {
        return Err(invalid());
    }
    let mut methods = vec![0; n as usize];
    tcp.read_exact(&mut methods).await?;
    if !methods.contains(&0) {
        tcp.write_all(&[5, 255]).await?;
        return Err(invalid());
    }
    tcp.write_all(&[5, 0]).await?;
    let mut header = [0; 4];
    tcp.read_exact(&mut header).await?;
    if header[..3] != [5, 1, 0] {
        return Err(invalid());
    }
    let host = match header[3] {
        1 => {
            let mut ip = [0; 4];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv4Addr::from(ip).to_string()
        }
        4 => {
            let mut ip = [0; 16];
            tcp.read_exact(&mut ip).await?;
            std::net::Ipv6Addr::from(ip).to_string()
        }
        3 => {
            let len = tcp.read_u8().await?;
            if len == 0 {
                return Err(invalid());
            }
            let mut name = vec![0; len as usize];
            tcp.read_exact(&mut name).await?;
            let s = String::from_utf8(name).map_err(|_| invalid())?;
            if s.chars().any(|c| c.is_control()) {
                return Err(invalid());
            }
            s
        }
        _ => return Err(invalid()),
    };
    let port = tcp.read_u16().await?;
    if port == 0 {
        return Err(invalid());
    }
    Ok((host, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn handshake(bytes: Vec<u8>) -> (Vec<u8>, std::io::Result<(String, u16)>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut tcp, _) = listener.accept().await.unwrap();
            socks_destination(&mut tcp).await
        });
        let mut tcp = TcpStream::connect(address).await.unwrap();
        let greeting_length = 2 + bytes[1] as usize;
        tcp.write_all(&bytes[..greeting_length]).await.unwrap();
        let mut reply = vec![0; 2];
        tcp.read_exact(&mut reply).await.unwrap();
        if reply[1] != 255 {
            tcp.write_all(&bytes[greeting_length..]).await.unwrap();
        }
        (reply, server.await.unwrap())
    }
    #[tokio::test]
    async fn socks_connect_keeps_dns_at_ssh_server() {
        let mut bytes = vec![5, 1, 0, 5, 1, 0, 3, 11];
        bytes.extend_from_slice(b"example.org");
        bytes.extend_from_slice(&[1, 187]);
        let (reply, result) = handshake(bytes).await;
        assert_eq!(reply, vec![5, 0]);
        assert_eq!(result.unwrap(), ("example.org".into(), 443));
    }
    #[tokio::test]
    async fn socks_rejects_unoffered_authentication() {
        let (reply, result) = handshake(vec![5, 1, 2]).await;
        assert_eq!(reply, vec![5, 255]);
        assert!(result.is_err());
    }
    #[tokio::test]
    async fn socks_rejects_udp_and_zero_destination_port() {
        let (_, udp) = handshake(vec![5, 1, 0, 5, 3, 0, 1, 127, 0, 0, 1, 0, 80]).await;
        assert!(udp.is_err());
        let (_, zero) = handshake(vec![5, 1, 0, 5, 1, 0, 1, 127, 0, 0, 1, 0, 0]).await;
        assert!(zero.is_err());
    }
}
