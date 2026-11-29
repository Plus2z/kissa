//! Global application state managing active terminal sessions.

use kissa_core::manager::SessionManager;
use kissa_core::protocol::{ServerMessage, SshTarget};
use kissa_core::session::{Session, SessionSummary};
use tokio::sync::broadcast;

#[derive(Clone, Default)]
pub struct AppState {
    manager: SessionManager,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            manager: SessionManager::new(),
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<ServerMessage> {
        self.manager.subscribe_events()
    }

    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.manager.get_session(id)
    }

    pub fn create_session(&self, ssh_target: Option<SshTarget>) -> Result<Session, anyhow::Error> {
        self.manager.create_session(ssh_target)
    }

    pub fn create_session_with_shell(
        &self,
        ssh_target: Option<SshTarget>,
        shell: Option<String>,
    ) -> Result<Session, anyhow::Error> {
        self.manager
            .create_session_with_shell_and_hook(ssh_target, shell, |_| {})
    }

    pub fn dispose_session(&self, id: &str) -> bool {
        self.manager.dispose_session(id)
    }

    pub fn list_sessions(&self) -> Vec<SessionSummary> {
        self.manager.list_sessions()
    }

    pub fn shutdown_all(&self) {
        self.manager.shutdown_all();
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

