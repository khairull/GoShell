//! Immutable full-vault snapshots. Concurrent writers append siblings; a later sync merges all heads.
//! No correctness dependency on undocumented conditional media replacement in Drive v3.
use super::{cloud_err, enc, http};
use crate::CoreError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[derive(Debug, Clone)]
pub(super) struct Node {
    pub id: String,
    pub parents: Vec<String>,
    pub modified: String,
}
#[derive(Serialize, Deserialize)]
struct Graph {
    goshell: u8,
    parents: Vec<String>,
}
fn base() -> String {
    #[cfg(test)]
    {
        if let Some(s) = TEST_BASE.lock().unwrap().as_ref() {
            return s.clone();
        }
    }
    "https://www.googleapis.com".into()
}
#[cfg(test)]
static TEST_BASE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
fn check(r: &reqwest::Response) -> Result<(), CoreError> {
    if r.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(CoreError::CloudAuth {
            provider: "Google Drive".into(),
        });
    }
    if !r.status().is_success() {
        return Err(cloud_err(format!(
            "Google Drive HTTP {}",
            r.status().as_u16()
        )));
    }
    Ok(())
}
async fn bytes(mut r: reqwest::Response, max: usize) -> Result<Vec<u8>, CoreError> {
    check(&r)?;
    if r.content_length().is_some_and(|n| n > max as u64) {
        return Err(cloud_err("Respons Drive terlalu besar"));
    }
    let mut data = Vec::new();
    while let Some(b) = r.chunk().await.map_err(cloud_err)? {
        if data.len() + b.len() > max {
            return Err(cloud_err("Respons Drive terlalu besar"));
        }
        data.extend(b);
    }
    Ok(data)
}
pub(super) async fn list(token: &str) -> Result<Vec<Node>, CoreError> {
    let mut result = vec![];
    let mut page = String::new();
    loop {
        let url = format!(
            "{}/drive/v3/files?spaces=appDataFolder&q=trashed%3Dfalse&fields=nextPageToken,files(id,name,description,modifiedTime)&pageSize=100{}",
            base(),
            if page.is_empty() {
                String::new()
            } else {
                format!("&pageToken={}", enc(&page))
            }
        );
        let r = http()?
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(cloud_err)?;
        let v: Value =
            serde_json::from_slice(&bytes(r, 2 * 1024 * 1024).await?).map_err(cloud_err)?;
        for f in v["files"]
            .as_array()
            .ok_or_else(|| cloud_err("Daftar Drive tidak valid"))?
        {
            let name = f["name"].as_str().unwrap_or("");
            if name != "vault.goshell"
                && !(name.starts_with("goshell-vault-") && name.ends_with(".goshell"))
            {
                continue;
            }
            let id = f["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() < 256)
                .ok_or_else(|| cloud_err("ID Drive tidak valid"))?
                .to_owned();
            let parents = if name == "vault.goshell" {
                vec![]
            } else {
                let g: Graph = serde_json::from_str(f["description"].as_str().unwrap_or(""))
                    .map_err(|_| cloud_err("Graf snapshot Drive tidak valid"))?;
                if g.goshell != 1
                    || g.parents.len() > 32
                    || g.parents.iter().any(|s| s.len() > 255 || s == &id)
                {
                    return Err(cloud_err("Graf snapshot Drive tidak valid"));
                }
                g.parents
            };
            result.push(Node {
                id,
                parents,
                modified: f["modifiedTime"].as_str().unwrap_or("").into(),
            });
            if result.len() > 16384 {
                return Err(cloud_err(
                    "Riwayat Drive terlalu besar. Bersihkan riwayat lama melalui halaman Akun.",
                ));
            }
        }
        let next = v["nextPageToken"].as_str().unwrap_or("");
        if next.is_empty() {
            break;
        }
        if next == page || next.len() > 4096 {
            return Err(cloud_err("Pagination Drive tidak valid"));
        }
        page = next.into();
    }
    Ok(result)
}
pub(super) fn heads(nodes: &[Node]) -> Result<Vec<Node>, CoreError> {
    let parents: std::collections::HashSet<&str> = nodes
        .iter()
        .flat_map(|n| n.parents.iter().map(String::as_str))
        .collect();
    let mut h: Vec<_> = nodes
        .iter()
        .filter(|n| !parents.contains(n.id.as_str()))
        .cloned()
        .collect();
    if nodes.len() > 0 && h.is_empty() || h.len() > 32 {
        return Err(cloud_err(
            "Terlalu banyak cabang/konflik pada riwayat Drive",
        ));
    }
    h.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.id.cmp(&b.id)));
    Ok(h)
}
pub(super) async fn find(token: &str) -> Result<Vec<Node>, CoreError> {
    {
        let nodes = list(token).await?;
        if nodes.len() > 4096 {
            return Err(cloud_err(
                "Bersihkan riwayat lama Drive sebelum sinkronisasi",
            ));
        }
        heads(&nodes)
    }
}
pub(super) async fn download(token: &str, node: &Node) -> Result<Vec<u8>, CoreError> {
    let r = http()?
        .get(format!(
            "{}/drive/v3/files/{}?alt=media",
            base(),
            enc(&node.id)
        ))
        .bearer_auth(token)
        .send()
        .await
        .map_err(cloud_err)?;
    bytes(r, 64 * 1024 * 1024).await
}
pub(super) async fn upload(token: &str, blob: Vec<u8>, parents: &[Node]) -> Result<(), CoreError> {
    let boundary = format!("goshell-{}", uuid::Uuid::new_v4());
    let description = serde_json::to_string(&Graph {
        goshell: 1,
        parents: parents.iter().map(|n| n.id.clone()).collect(),
    })
    .map_err(cloud_err)?;
    let meta = json!({"name":format!("goshell-vault-{}.goshell",uuid::Uuid::new_v4()),"parents":["appDataFolder"],"description":description});
    let mut body=format!("--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
    body.extend(blob);
    body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    let r = http()?
        .post(format!(
            "{}/upload/drive/v3/files?uploadType=multipart",
            base()
        ))
        .bearer_auth(token)
        .header(
            "Content-Type",
            format!("multipart/related; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(cloud_err)?;
    check(&r)
}
pub(super) async fn prune(token: &str) -> Result<usize, CoreError> {
    let nodes = list(token).await?;
    let heads = heads(&nodes)?;
    let mut n = 0;
    for node in nodes {
        if heads.iter().any(|h| h.id == node.id) {
            continue;
        }
        let r = http()?
            .delete(format!("{}/drive/v3/files/{}", base(), enc(&node.id)))
            .bearer_auth(token)
            .send()
            .await
            .map_err(cloud_err)?;
        check(&r)?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// `TEST_BASE` dipakai bersama: tes Drive dijalankan satu per satu.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct Mock {
        server: tokio::task::JoinHandle<()>,
    }
    impl Drop for Mock {
        fn drop(&mut self) {
            self.server.abort();
            *TEST_BASE.lock().unwrap() = None;
        }
    }

    #[tokio::test]
    async fn drive_appends_concurrent_snapshots_and_prunes_only_ancestors() {
        let _serial = SERIAL.lock().await;
        let _mock = mock_drive().await;
        upload("dummy-token", b"a".to_vec(), &[]).await.unwrap();
        let parent = find("dummy-token").await.unwrap();
        upload("dummy-token", b"b".to_vec(), &parent).await.unwrap();
        upload("dummy-token", b"c".to_vec(), &parent).await.unwrap();
        let siblings = find("dummy-token").await.unwrap();
        assert_eq!(siblings.len(), 2);
        let mut contents = vec![];
        for n in &siblings {
            contents.push(download("dummy-token", n).await.unwrap());
        }
        contents.sort();
        assert_eq!(contents, [b"b".to_vec(), b"c".to_vec()]);
        upload("dummy-token", b"combined".to_vec(), &siblings)
            .await
            .unwrap();
        assert_eq!(find("dummy-token").await.unwrap().len(), 1);
        assert_eq!(prune("dummy-token").await.unwrap(), 3);
        let heads = find("dummy-token").await.unwrap();
        assert_eq!(
            download("dummy-token", &heads[0]).await.unwrap(),
            b"combined"
        );
    }

    /// L1(d): dua perangkat mengunggah snapshot bersamaan (dua *head*). Sync berikutnya harus mengunduh
    /// **semua** head (`download_all`), menggabungkan isinya, lalu mengunggah satu snapshot gabungan.
    #[tokio::test]
    async fn sync_menggabung_semua_snapshot_drive_bersamaan() {
        use crate::sync::CloudProvider;
        use crate::vault::Vault;
        let _serial = SERIAL.lock().await;
        let _mock = mock_drive().await;
        let dir = std::env::temp_dir().join(format!("goshell-drive-sync-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let pw = || "rahasia-panjang-1".to_string();
        let drive = || {
            vec![CloudProvider::GoogleDrive {
                access_token: "dummy-token".into(),
            }]
        };

        let a = Vault::create(p("a.goshell"), pw()).unwrap();
        a.clone().sync(drive()).await.unwrap(); // snapshot awal
        let base = find("dummy-token").await.unwrap();
        assert_eq!(base.len(), 1);
        std::fs::copy(p("a.goshell"), p("b.goshell")).unwrap();
        std::fs::copy(p("a.goshell"), p("c.goshell")).unwrap();
        let b = Vault::unlock(p("b.goshell"), pw()).unwrap();
        let c = Vault::unlock(p("c.goshell"), pw()).unwrap();

        // A dan B masing-masing menambah host lalu mengunggah dari snapshot yang sama → dua head
        let host = |label: &str| crate::model::Host {
            label: label.into(),
            ..crate::vault::tests::sample()
        };
        a.upsert_host(host("dari-a")).unwrap();
        b.upsert_host(host("dari-b")).unwrap();
        upload("dummy-token", a.encrypted_blob().unwrap(), &base)
            .await
            .unwrap();
        upload("dummy-token", b.encrypted_blob().unwrap(), &base)
            .await
            .unwrap();
        assert_eq!(find("dummy-token").await.unwrap().len(), 2);

        // C sync: kedua head diunduh & digabung, lalu satu snapshot gabungan diunggah
        let report = c.clone().sync(drive()).await.unwrap();
        assert!(report.local_changed);
        assert_eq!(report.pushed, vec!["Google Drive".to_string()]);
        let mut labels: Vec<String> = c.hosts().into_iter().map(|h| h.label).collect();
        labels.sort();
        assert_eq!(labels, ["dari-a", "dari-b"]);
        let heads = find("dummy-token").await.unwrap();
        assert_eq!(heads.len(), 1, "snapshot gabungan menutup kedua cabang");

        // Snapshot gabungan berisi data kedua perangkat
        let merged = download("dummy-token", &heads[0]).await.unwrap();
        std::fs::write(p("d.goshell"), merged).unwrap();
        let d = Vault::unlock(p("d.goshell"), pw()).unwrap();
        assert_eq!(d.hosts().len(), 2);

        drop((a, b, c, d));
        std::fs::remove_dir_all(dir).ok();
    }

    async fn mock_drive() -> Mock {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        *TEST_BASE.lock().unwrap() = Some(format!(
            "http://127.0.0.1:{}",
            listener.local_addr().unwrap().port()
        ));
        let store = Arc::new(Mutex::new(Vec::<(Value, Vec<u8>)>::new()));
        let backend = store.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                let backend = backend.clone();
                tokio::spawn(async move {
                    let mut req = vec![];
                    let mut b = [0u8; 8192];
                    let header;
                    loop {
                        let n = tcp.read(&mut b).await.unwrap();
                        assert!(n > 0);
                        req.extend(&b[..n]);
                        if let Some(i) = req.windows(4).position(|s| s == b"\r\n\r\n") {
                            header = i + 4;
                            break;
                        }
                    }
                    let headers = String::from_utf8_lossy(&req[..header]).to_string();
                    assert!(
                        headers
                            .to_ascii_lowercase()
                            .contains("authorization: bearer dummy-token")
                    );
                    let size = headers
                        .lines()
                        .filter_map(|l| l.split_once(':'))
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                        .map(|(_, v)| v.trim().parse::<usize>().unwrap())
                        .unwrap_or(0);
                    while req.len() < header + size {
                        let n = tcp.read(&mut b).await.unwrap();
                        assert!(n > 0);
                        req.extend(&b[..n]);
                    }
                    let path = headers.split_whitespace().nth(1).unwrap();
                    let method = headers.split_whitespace().next().unwrap();
                    let mut status = "200 OK";
                    let mut body = vec![];
                    if method == "POST" {
                        assert!(path.starts_with("/upload/drive/v3/files?"));
                        let data = &req[header..];
                        let start = data.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
                        let end = data[start..]
                            .windows(4)
                            .position(|b| b == b"\r\n--")
                            .unwrap()
                            + start;
                        let mut meta: Value = serde_json::from_slice(&data[start..end]).unwrap();
                        assert_eq!(meta["parents"][0], "appDataFolder");
                        let marker = b"Content-Type: application/octet-stream\r\n\r\n";
                        let start = data
                            .windows(marker.len())
                            .position(|b| b == marker)
                            .unwrap()
                            + marker.len();
                        let end = data[start..]
                            .windows(4)
                            .rposition(|b| b == b"\r\n--")
                            .unwrap()
                            + start;
                        let mut store = backend.lock().unwrap();
                        let id = format!("file-{}", store.len() + 1);
                        meta["id"] = json!(id);
                        meta["modifiedTime"] = json!(format!("{:04}", store.len()));
                        store.push((meta, data[start..end].to_vec()));
                        body = b"{}".to_vec();
                    } else if method == "DELETE" {
                        let id = path.rsplit('/').next().unwrap();
                        backend.lock().unwrap().retain(|(n, _)| n["id"] != id);
                        status = "204 No Content";
                    } else if path.contains("alt=media") {
                        let id = path.split('?').next().unwrap().rsplit('/').next().unwrap();
                        body = backend
                            .lock()
                            .unwrap()
                            .iter()
                            .find(|(n, _)| n["id"] == id)
                            .unwrap()
                            .1
                            .clone();
                    } else {
                        body=serde_json::to_vec(&json!({"files":backend.lock().unwrap().iter().map(|(n,_)|n.clone()).collect::<Vec<_>>()})).unwrap();
                    }
                    tcp.write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                    tcp.write_all(&body).await.unwrap();
                });
            }
        });
        Mock { server }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_siblings_are_both_heads_until_a_merge_snapshot_exists() {
        let n = |id: &str, parents: Vec<&str>| Node {
            id: id.into(),
            parents: parents.into_iter().map(str::to_owned).collect(),
            modified: String::new(),
        };
        let mut nodes = vec![n("a", vec![]), n("b", vec!["a"]), n("c", vec!["a"])];
        assert_eq!(
            heads(&nodes)
                .unwrap()
                .iter()
                .map(|n| n.id.as_str())
                .collect::<Vec<_>>(),
            ["b", "c"]
        );
        nodes.push(n("d", vec!["b", "c"]));
        assert_eq!(heads(&nodes).unwrap()[0].id, "d");
        nodes.remove(0);
        assert_eq!(heads(&nodes).unwrap()[0].id, "d");
        assert!(heads(&[n("bad", vec!["bad"])]).is_err());
    }
}
