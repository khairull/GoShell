use crate::state::{ApiError, ApiResult, Runtime};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::State;
#[tauri::command]
pub async fn monitor_open(state: State<'_, Runtime>, host_id: String) -> ApiResult<Value> {
    let w = state.work()?;
    if w.monitors.lock().unwrap().len() >= 8 {
        return Err(ApiError::new("limit", "Maksimal 8 monitor server"));
    }
    let target = w.target(&host_id)?;
    let monitor = tokio::select! {_=w.cancel.cancelled()=>return Err(ApiError::locked()),r=tokio::time::timeout(Duration::from_secs(240),goshell_core::ServerMonitor::connect(target))=>r.map_err(|_|ApiError::new("timeout","Monitor server tidak merespons"))?.map_err(|e|w.error(e))?};
    let info = tokio::select! {_=w.cancel.cancelled()=>return Err(ApiError::locked()),r=tokio::time::timeout(Duration::from_secs(20),monitor.info())=>r.map_err(|_|ApiError::new("timeout","Informasi server tidak merespons"))?.map_err(|e|w.error(e))?};
    w.check()?;
    let id = uuid::Uuid::new_v4().to_string();
    w.monitors.lock().unwrap().insert(id.clone(), monitor);
    Ok(json!({"id":id,"info":info}))
}
#[tauri::command]
pub async fn monitor_sample(
    state: State<'_, Runtime>,
    id: String,
) -> ApiResult<goshell_core::ServerSample> {
    let w = state.work()?;
    let monitor = w
        .monitors
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| ApiError::new("closed", "Monitor ditutup"))?;
    tokio::select! {_=w.cancel.cancelled()=>Err(ApiError::locked()),r=tokio::time::timeout(Duration::from_secs(15),monitor.sample())=>r.map_err(|_|ApiError::new("timeout","Sampel server tidak merespons"))?.map_err(|e|w.error(e))}
}
#[tauri::command]
pub async fn monitor_close(state: State<'_, Runtime>, id: String) -> ApiResult<()> {
    let w = state.work()?;
    let monitor = w.monitors.lock().unwrap().remove(&id);
    if let Some(m) = monitor {
        let _ = tokio::time::timeout(Duration::from_secs(3), m.close()).await;
    }
    Ok(())
}
