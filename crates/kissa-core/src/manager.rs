//! Shared terminal session manager and danger-command enforcement for kissa-server and kissa-tauri.

use crate::danger::match_danger;
use crate::protocol::{ServerMessage, SshTarget};
use crate::session::{Session, SessionSummary};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct SessionManager {
    sessions: Arc<RwLock<HashMap<String, Session>>>,
    events_tx: broadcast::Sender<ServerMessage>,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
            events_tx,
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<ServerMessage> {
        self.events_tx.subscribe()
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.sessions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        self.create_session_with_shell_and_hook(ssh_target, None, |_| {})
    }

    pub fn create_session_with_hook(
        &self,
        ssh_target: Option<SshTarget>,
        on_dispose: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Session, anyhow::Error> {
        self.create_session_with_shell_and_hook(ssh_target, None, on_dispose)
    }

    pub fn create_session_with_shell_and_hook(
        &self,
        ssh_target: Option<SshTarget>,
        shell: Option<String>,
        on_dispose: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Session, anyhow::Error> {
        let sessions_clone = Arc::clone(&self.sessions);
        let events_tx_exit = self.events_tx.clone();
        let session = Session::new_with_options(
            ssh_target,
            shell,
            Some(self.events_tx.clone()),
            move |sid| {
                let removed = sessions_clone
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&sid)
                    .is_some();
                on_dispose(sid.clone());
                if removed {
                    let _ = events_tx_exit.send(ServerMessage::SessionEvent {
                        session_id: sid,
                        event: "removed".to_string(),
                        summary: None,
                        command: None,
                        exit_code: None,
                        duration_ms: None,
                        prompt: None,
                        seq: None,
                    });
                }
            },
        )?;
        self.sessions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.id.clone(), session.clone());
        let _ = self.events_tx.send(ServerMessage::SessionEvent {
            session_id: session.id.clone(),
            event: "created".to_string(),
            summary: Some(Box::new(session.summary())),
            command: None,
            exit_code: None,
            duration_ms: None,
            prompt: None,
            seq: None,
        });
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
            let _ = self.events_tx.send(ServerMessage::SessionEvent {
                session_id: id.to_string(),
                event: "removed".to_string(),
                summary: None,
                command: None,
                exit_code: None,
                duration_ms: None,
                prompt: None,
                seq: None,
            });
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

    #[tokio::test]
    async fn test_session_manager_broadcast_events() {
        let mgr = SessionManager::new();
        let mut rx = mgr.subscribe_events();

        let session = mgr.create_session(None).expect("Create session");
        let sid = session.id.clone();

        let created = rx.recv().await.expect("Should receive created event");
        match created {
            ServerMessage::SessionEvent {
                session_id,
                event,
                summary,
                ..
            } => {
                assert_eq!(session_id, sid);
                assert_eq!(event, "created");
                assert!(summary.is_some());
            }
            other => panic!("Expected SessionEvent created, got {:?}", other),
        }

        assert!(mgr.dispose_session(&sid));
        let removed = rx.recv().await.expect("Should receive removed event");
        match removed {
            ServerMessage::SessionEvent {
                session_id,
                event,
                summary,
                ..
            } => {
                assert_eq!(session_id, sid);
                assert_eq!(event, "removed");
                assert!(summary.is_none());
            }
            other => panic!("Expected SessionEvent removed, got {:?}", other),
        }
    }
}
