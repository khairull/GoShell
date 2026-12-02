use crate::state::{ApiError, ApiResult, Runtime, Workspace};
use goshell_core::{AuthRequest, CoreError, InteractiveAuth};
use serde_json::{Value, json};
use std::{
    sync::Weak,
    time::{Duration, Instant},
};
use tauri::State;
pub struct PendingAuth {
    pub request: AuthRequest,
    pub created: Instant,
    pub sender: tokio::sync::oneshot::Sender<Option<Vec<String>>>,
}
pub struct DesktopAuth {
    work: Weak<Workspace>,
}
impl std::fmt::Debug for DesktopAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopAuth").finish_non_exhaustive()
    }
}
impl DesktopAuth {
    pub fn new(work: Weak<Workspace>) -> Self {
        Self { work }
    }
}
impl InteractiveAuth for DesktopAuth {
    fn request<'a>(
        &'a self,
        request: AuthRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<String>, CoreError>> + Send + 'a>,
    > {
        Box::pin(async move {
            let w = self.work.upgrade().ok_or(CoreError::Cancelled)?;
            w.check().map_err(|_| CoreError::Cancelled)?;
            if request.name.len() > 4096 || request.instructions.len() > 8192 {
                return Err(CoreError::Cancelled);
            }
            let id = uuid::Uuid::new_v4().to_string();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            {
                let mut pending = w.auth.lock().unwrap();
                pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(120));
                if pending.len() >= 24 {
                    return Err(CoreError::Cancelled);
                }
                pending.insert(
                    id.clone(),
                    PendingAuth {
                        request,
                        created: Instant::now(),
                        sender,
                    },
                );
            }
            struct Cleanup {
                work: Weak<Workspace>,
                id: String,
            }
            impl Drop for Cleanup {
                fn drop(&mut self) {
                    if let Some(w) = self.work.upgrade() {
                        w.auth.lock().unwrap().remove(&self.id);
                    }
                }
            }
            let _cleanup = Cleanup {
                work: self.work.clone(),
                id,
            };
            tokio::select! {_=w.cancel.cancelled()=>Err(CoreError::Cancelled),r=tokio::time::timeout(Duration::from_secs(120),receiver)=>r.ok().and_then(Result::ok).flatten().ok_or(CoreError::Cancelled)}
        })
    }
}
#[tauri::command]
pub fn auth_requests(state: State<'_, Runtime>) -> ApiResult<Vec<Value>> {
    let w = state.work()?;
    let mut pending = w.auth.lock().unwrap();
    pending.retain(|_, p| p.created.elapsed() < Duration::from_secs(120));
    Ok(pending
        .iter()
        .map(|(id, p)| json!({"id":id,"request":p.request}))
        .collect())
}
#[tauri::command]
pub fn auth_respond(
    state: State<'_, Runtime>,
    id: String,
    answers: Option<Vec<String>>,
) -> ApiResult<()> {
    let w = state.work()?;
    let mut pending = w.auth.lock().unwrap();
    complete(&mut pending, &id, answers)
}
fn complete(
    pending: &mut std::collections::HashMap<String, PendingAuth>,
    id: &str,
    answers: Option<Vec<String>>,
) -> ApiResult<()> {
    let p = pending
        .get(id)
        .ok_or_else(|| ApiError::new("expired", "Permintaan autentikasi kedaluwarsa"))?;
    if p.created.elapsed() >= Duration::from_secs(120) {
        pending.remove(id);
        return Err(ApiError::new(
            "expired",
            "Permintaan autentikasi kedaluwarsa",
        ));
    }
    if let Some(a) = answers.as_ref() {
        if a.len() != p.request.prompts.len() || a.iter().any(|a| a.len() > 8192) {
            return Err(ApiError::new("invalid", "Jawaban autentikasi tidak valid"));
        }
    }
    let p = pending.remove(id).unwrap();
    let _ = p.sender.send(answers);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_are_one_use_bounded_and_expire() {
        let mut map = std::collections::HashMap::new();
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let request = AuthRequest {
            host: "dummy:22".into(),
            username: "dummy".into(),
            name: String::new(),
            instructions: String::new(),
            prompts: vec![goshell_core::AuthPrompt {
                prompt: "Verification code".into(),
                echo: false,
            }],
        };
        map.insert(
            "one".into(),
            PendingAuth {
                request: request.clone(),
                created: Instant::now(),
                sender: tx,
            },
        );
        assert!(complete(&mut map, "one", Some(vec![])).is_err());
        assert!(map.contains_key("one"));
        complete(&mut map, "one", Some(vec!["123456".into()])).unwrap();
        assert_eq!(rx.try_recv().unwrap(), Some(vec!["123456".into()]));
        assert!(complete(&mut map, "one", None).is_err());
        let (tx, _rx) = tokio::sync::oneshot::channel();
        map.insert(
            "expired".into(),
            PendingAuth {
                request,
                created: Instant::now() - Duration::from_secs(121),
                sender: tx,
            },
        );
        assert_eq!(
            complete(&mut map, "expired", Some(vec!["123456".into()]))
                .unwrap_err()
                .code,
            "expired"
        );
        assert!(map.is_empty());
    }
}
