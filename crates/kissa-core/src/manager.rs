//! Shared terminal session manager and danger-command enforcement for kissa-server and kissa-tauri.

use crate::danger::match_danger;
use crate::protocol::SshTarget;
use crate::session::{Session, SessionSummary};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

#[derive(Clone, Default)]
pub struct SessionManager {
    sessions: Arc<RwLock<HashMap<String, Session>>>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        self.create_session_with_hook(ssh_target, |_| {})
    }

    pub fn create_session_with_hook(
        &self,
        ssh_target: Option<SshTarget>,
        on_dispose: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Session, anyhow::Error> {
        let sessions_clone = Arc::clone(&self.sessions);
        let session = Session::new(ssh_target, move |sid| {
            sessions_clone
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&sid);
            on_dispose(sid);
        })?;
        self.sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.id.clone(), session.clone());
        Ok(session)
    }

    pub fn dispose_session(&self, id: &str) -> bool {
        let session = self
            .sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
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
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|s| s.summary())
            .collect();
        list.sort_by_key(|b| std::cmp::Reverse(b.last_active_at));
        list
    }

    pub fn shutdown_all(&self) {
        let sessions: Vec<Session> = {
            let mut map = self.sessions.write().unwrap_or_else(|e| e.into_inner());
            map.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            session.dispose();
        }
    }
}

/// Checks whether a command triggers a danger rule.
///
/// Returns `true` if the command is allowed to execute, or `false` if blocked
/// (after sending a system notice to the session).
pub fn check_danger_command(session: &Session, text: &str, confirmed: Option<bool>) -> bool {
    if let Some(rule) = match_danger(text) {
        if confirmed != Some(true) {
            session.send_system(&format!(
                "⛔ 已拦截危险命令(未确认):{}。命令未执行。",
                rule.message
            ));
            return false;
        }
        session.send_system(&format!("⚠️ 危险命令已确认执行:{}", rule.message));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ServerMessage;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn test_session_manager_lifecycle() {
        let mgr = SessionManager::new();
        let s1 = mgr.create_session(None).expect("Create session 1");
        let s2 = mgr.create_session(None).expect("Create session 2");
        let id1 = s1.id.clone();
        let id2 = s2.id.clone();

        assert!(mgr.get_session(&id1).is_some());
        assert!(mgr.get_session(&id2).is_some());
        assert_eq!(mgr.list_sessions().len(), 2);

        assert!(mgr.dispose_session(&id1));
        assert!(!mgr.dispose_session(&id1));
        assert!(mgr.get_session(&id1).is_none());
        assert_eq!(mgr.list_sessions().len(), 1);

        mgr.shutdown_all();
        assert!(mgr.get_session(&id2).is_none());
        assert_eq!(mgr.list_sessions().len(), 0);
    }

    #[tokio::test]
    async fn test_session_manager_create_with_hook() {
        let mgr = SessionManager::new();
        let session = mgr
            .create_session_with_hook(None, |_sid| {})
            .expect("Create session with hook");
        let sid = session.id.clone();
        assert!(mgr.get_session(&sid).is_some());
        assert!(mgr.dispose_session(&sid));
        assert!(mgr.get_session(&sid).is_none());
    }

    #[tokio::test]
    async fn test_check_danger_command() {
        let mgr = SessionManager::new();
        let session = mgr.create_session(None).expect("Create session");
        let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();
        session.attach(tx, 0, false);

        // Drain any startup messages
        while rx.try_recv().is_ok() {}

        // Safe command is allowed without system notice
        assert!(check_danger_command(&session, "echo hello", None));
        let mut safe_sys = false;
        while let Ok(msg) = rx.try_recv() {
            if matches!(msg, ServerMessage::System { .. }) {
                safe_sys = true;
            }
        }
        assert!(!safe_sys);

        // Dangerous command without confirmation is blocked
        assert!(!check_danger_command(&session, "rm -rf /", None));
        let mut saw_block = false;
        while let Ok(msg) = rx.try_recv() {
            if let ServerMessage::System { text, .. } = msg {
                if text.contains("已拦截危险命令") {
                    saw_block = true;
                }
            }
        }
        assert!(saw_block, "Expected system block notice for unconfirmed danger command");

        // Lowercase SQL drop without confirmation is blocked
        assert!(!check_danger_command(&session, "drop table users", Some(false)));

        // Confirmed dangerous command is allowed with warning
        assert!(check_danger_command(&session, "rm -rf /", Some(true)));
        let mut saw_confirm = false;
        while let Ok(msg) = rx.try_recv() {
            if let ServerMessage::System { text, .. } = msg {
                if text.contains("危险命令已确认执行") {
                    saw_confirm = true;
                }
            }
        }
        assert!(saw_confirm, "Expected system confirmation warning for confirmed danger command");

        mgr.shutdown_all();
    }
}
