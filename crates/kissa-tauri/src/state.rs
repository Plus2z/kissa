//! Global application state managing active terminal sessions for Tauri desktop app.

use kissa_core::manager::SessionManager;
use kissa_core::protocol::{ServerMessage, SshTarget};
use kissa_core::session::{Session, SessionSummary};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::{broadcast, mpsc, oneshot};

#[derive(Clone)]
pub struct AppState {
    pub manager: SessionManager,
    pub active_session: Arc<RwLock<Option<Session>>>,
    pub pending_size: Arc<RwLock<Option<(u16, u16)>>>,
    pub client_tx: Arc<Mutex<Option<mpsc::UnboundedSender<ServerMessage>>>>,
    pub broadcast_cancel: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    pub hostname: String,
}

fn clear_if_active(active: &Arc<RwLock<Option<Session>>>, id: &str) {
    let removed = {
        let mut guard = active.write().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|a| a.id == id) {
            guard.take()
        } else {
            None
        }
    };
    drop(removed);
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let hostname = nix::unistd::gethostname()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_else(|_| "localhost".to_string());

        Self {
            manager: SessionManager::new(),
            active_session: Arc::new(RwLock::new(None)),
            pending_size: Arc::new(RwLock::new(None)),
            client_tx: Arc::new(Mutex::new(None)),
            broadcast_cancel: Arc::new(Mutex::new(None)),
            hostname,
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<ServerMessage> {
        self.manager.subscribe_events()
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.manager.get_session(id)
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        self.create_session_with_shell(ssh_target, None)
    }

    pub fn create_session_with_shell(
        &self,
        ssh_target: Option<SshTarget>,
        shell: Option<String>,
    ) -> Result<Session, anyhow::Error> {
        let active_clone = Arc::clone(&self.active_session);
        let session = self.manager.create_session_with_shell_and_hook(
            ssh_target,
            shell,
            move |sid| {
                clear_if_active(&active_clone, &sid);
            },
        )?;

        if let Some((cols, rows)) = *self.pending_size.read().unwrap_or_else(|e| e.into_inner()) {
            session.resize(cols, rows);
        }

        Ok(session)
    }

    pub fn dispose_session(&self, id: &str) -> bool {
        let disposed = self.manager.dispose_session(id);
        if disposed {
            clear_if_active(&self.active_session, id);
        }
        disposed
    }

    pub fn list_sessions(&self) -> Vec<SessionSummary> {
        self.manager.list_sessions()
    }

    pub fn shutdown_all(&self) {
        self.manager.shutdown_all();
        let removed = self
            .active_session
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(removed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_state_session_lifecycle_and_no_deadlock() {
        let state = AppState::new();
        let session = state.create_session(None).expect("Create session");
        let sid = session.id.clone();

        // Set as active session
        *state.active_session.write().unwrap() = Some(session.clone());

        assert!(state.get_session(&sid).is_some());
        let list = state.list_sessions();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, sid);

        // Disposing active session must NOT deadlock!
        let disposed = state.dispose_session(&sid);
        assert!(disposed);
        assert!(state.get_session(&sid).is_none());
        assert!(state.active_session.read().unwrap().is_none());
    }

    #[test]
    fn test_app_state_shutdown_all() {
        let state = AppState::new();
        let s1 = state.create_session(None).expect("Create session 1");
        let _s2 = state.create_session(None).expect("Create session 2");
        *state.active_session.write().unwrap() = Some(s1);

        assert_eq!(state.list_sessions().len(), 2);
        state.shutdown_all();
        assert_eq!(state.list_sessions().len(), 0);
        assert!(state.active_session.read().unwrap().is_none());
    }
}


