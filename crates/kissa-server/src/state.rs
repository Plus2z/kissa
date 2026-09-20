//! Global application state managing active terminal sessions.

use kissa_core::protocol::SshTarget;
use kissa_core::session::{Session, SessionSummary};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Clone)]
pub struct AppState {
    sessions: Arc<RwLock<HashMap<String, Session>>>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.sessions.read().unwrap().get(id).cloned()
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        let sessions_clone = Arc::clone(&self.sessions);
        let session = Session::new(ssh_target, move |sid| {
            sessions_clone.write().unwrap().remove(&sid);
        })?;
        self.sessions
            .write()
            .unwrap()
            .insert(session.id.clone(), session.clone());
        Ok(session)
    }

    pub fn dispose_session(&self, id: &str) -> bool {
        let session = self.sessions.write().unwrap().remove(id);
        if let Some(s) = session {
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_server_app_state() {
        let state = AppState::new();
        let session = state.create_session(None).expect("Create session");
        let sid = session.id.clone();

        assert!(state.get_session(&sid).is_some());
        assert_eq!(state.list_sessions().len(), 1);

        let disposed = state.dispose_session(&sid);
        assert!(disposed);
        assert!(state.get_session(&sid).is_none());
        assert_eq!(state.list_sessions().len(), 0);
    }
}

