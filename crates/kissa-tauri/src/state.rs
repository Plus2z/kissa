//! Global application state managing active terminal sessions for Tauri desktop app.

use kissa_core::protocol::{ServerMessage, SshTarget};
use kissa_core::session::{Session, SessionSummary};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::mpsc;

#[derive(Clone)]
pub struct AppState {
    pub sessions: Arc<RwLock<HashMap<String, Session>>>,
    pub active_session: Arc<RwLock<Option<Session>>>,
    pub pending_size: Arc<RwLock<Option<(u16, u16)>>>,
    pub client_tx: Arc<Mutex<Option<mpsc::UnboundedSender<ServerMessage>>>>,
    pub hostname: String,
}

impl AppState {
    pub fn new() -> Self {
        let hostname = nix::unistd::gethostname()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_else(|_| "localhost".to_string());

        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            active_session: Arc::new(RwLock::new(None)),
            pending_size: Arc::new(RwLock::new(None)),
            client_tx: Arc::new(Mutex::new(None)),
            hostname,
        }
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.sessions.read().unwrap().get(id).cloned()
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        let sessions_clone = Arc::clone(&self.sessions);
        let active_clone = Arc::clone(&self.active_session);
        let session = Session::new(ssh_target, move |sid| {
            sessions_clone.write().unwrap().remove(&sid);
            let is_active = active_clone
                .read()
                .unwrap()
                .as_ref()
                .map(|a| a.id == sid)
                .unwrap_or(false);
            if is_active {
                *active_clone.write().unwrap() = None;
            }
        })?;

        if let Some((cols, rows)) = *self.pending_size.read().unwrap() {
            session.resize(cols, rows);
        }

        self.sessions
            .write()
            .unwrap()
            .insert(session.id.clone(), session.clone());
        Ok(session)
    }

    pub fn dispose_session(&self, id: &str) -> bool {
        let session = self.sessions.write().unwrap().remove(id);
        if let Some(s) = session {
            let is_active = self
                .active_session
                .read()
                .unwrap()
                .as_ref()
                .map(|a| a.id == id)
                .unwrap_or(false);
            if is_active {
                *self.active_session.write().unwrap() = None;
            }
            s.dispose();
            true
        } else {
            false
        }
    }

    pub fn list_sessions(&self) -> Vec<SessionSummary> {
        let mut list: Vec<SessionSummary> = self
            .sessions
            .read()
            .unwrap()
            .values()
            .map(|s| s.summary())
            .collect();
        list.sort_by_key(|b| std::cmp::Reverse(b.last_active_at));
        list
    }

    pub fn shutdown_all(&self) {
        let mut map = self.sessions.write().unwrap();
        for (_, session) in map.drain() {
            session.dispose();
        }
        *self.active_session.write().unwrap() = None;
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


