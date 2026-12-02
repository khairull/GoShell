use crate::state::{ApiError, ApiResult, Runtime, Workspace};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tauri::State;

pub fn local_path(w: &Workspace, root: &str, path: &str) -> ApiResult<PathBuf> {
    let roots = w.local_roots.lock().unwrap();
    let base = roots
        .get(root)
        .ok_or_else(|| ApiError::new("scope", "Pilih folder lokal terlebih dahulu"))?;
    let target = std::fs::canonicalize(path)?;
    if !target.starts_with(base) {
        return Err(ApiError::new(
            "scope",
            "Lokasi berada di luar folder yang dipilih",
        ));
    }
    Ok(target)
}

fn entries(folder: &Path) -> ApiResult<Vec<Value>> {
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(folder)?.take(10000) {
        let e = entry?;
        let m = std::fs::symlink_metadata(e.path())?;
        let link = m.file_type().is_symlink();
        #[cfg(unix)]
        let perms = {
            use std::os::unix::fs::PermissionsExt;
            m.permissions().mode() & 0o7777
        };
        #[cfg(not(unix))]
        let perms = 0u32;
        rows.push(json!({
            "name": e.file_name().to_string_lossy(),
            "path": e.path().to_string_lossy(),
            "isDir": m.is_dir(),
            "isSymlink": link,
            "size": m.len(),
            "modified": m.modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            "permissions": perms,
        }));
    }
    rows.sort_by(|a, b| {
        b["isDir"]
            .as_bool()
            .cmp(&a["isDir"].as_bool())
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    Ok(rows)
}

#[tauri::command]
pub async fn local_choose(state: State<'_, Runtime>) -> ApiResult<Option<Value>> {
    let w = state.work()?;
    let Some(folder) = rfd::AsyncFileDialog::new()
        .set_title("Pilih folder lokal untuk SFTP")
        .pick_folder()
        .await
    else {
        return Ok(None);
    };
    w.check()?;
    let path = std::fs::canonicalize(folder.path())?;
    let files = entries(&path)?;
    let id = uuid::Uuid::new_v4().to_string();
    let mut roots = w.local_roots.lock().unwrap();
    if roots.len() >= 8 {
        roots.clear();
    }
    roots.insert(id.clone(), path.clone());
    Ok(Some(
        json!({"id": id, "path": path.to_string_lossy(), "files": files}),
    ))
}

#[tauri::command]
pub async fn local_list(
    state: State<'_, Runtime>,
    root_id: String,
    path: String,
) -> ApiResult<Vec<Value>> {
    let w = state.work()?;
    let path = local_path(&w, &root_id, &path)?;
    tokio::task::spawn_blocking(move || entries(&path))
        .await
        .map_err(|_| ApiError::new("task", "Tidak dapat membaca folder"))?
}
