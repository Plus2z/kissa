//! Tauri IPC commands for Kissa desktop app.

use crate::state::AppState;
use kissa_core::avatar::find_system_user_avatar;
use kissa_core::danger::{match_danger, DangerRule};
use kissa_core::protocol::{ClientMessage, ServerMessage, SshTarget};
use kissa_core::session::SessionSummary;
use kissa_core::ssh::SshHost;
use kissa_core::storage::{read_settings, write_settings, StoredSettings};
use serde::Deserialize;
use tauri::ipc::Channel;
use tauri::State;
use tokio::sync::mpsc;

#[derive(Deserialize)]
pub struct CreateSshSessionInput {
    pub user: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    pub port: Option<u16>,
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Deserialize)]
pub struct SshHostInput {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

#[tauri::command]
pub async fn session_subscribe(
    state: State<'_, AppState>,
    channel: Channel<ServerMessage>,
) -> Result<(), String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();
    *state.client_tx.lock().unwrap() = Some(tx);

    // Spawn channel forwarding loop
    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if channel.send(msg).is_err() {
                break;
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub async fn send_client_message(
    state: State<'_, AppState>,
    msg: ClientMessage,
) -> Result<(), String> {
    let active_opt = state.active_session.read().unwrap().clone();
    let tx_opt = state.client_tx.lock().unwrap().clone();

    match msg {
        ClientMessage::Attach {
            session_id,
            last_seq,
            want_raw,
        } => {
            let session = if let Some(ref sid) = session_id {
                if let Some(s) = state.get_session(sid) {
                    s
                } else {
                    state.create_session(None).map_err(|e| e.to_string())?
                }
            } else {
                state.create_session(None).map_err(|e| e.to_string())?
            };

            if let Some((cols, rows)) = *state.pending_size.read().unwrap() {
                session.resize(cols, rows);
            }

            let resumed = session_id.as_deref() == Some(&session.id);
            *state.active_session.write().unwrap() = Some(session.clone());

            if let Some(old_session) = active_opt {
                if old_session.id != session.id {
                    let state_detach = state.inner().clone();
                    old_session.detach(move |sid| {
                        state_detach.dispose_session(&sid);
                    });
                }
            }

            if let Some(ref tx) = tx_opt {
                let (cols, rows) = session.get_size();
                let actual_shell = session.shell.clone();

                let _ = tx.send(ServerMessage::Ready {
                    session_id: session.id.clone(),
                    resumed,
                    cols,
                    rows,
                    shell: actual_shell,
                    hostname: state.hostname.clone(),
                    seq: Some(0),
                });

                if resumed {
                    let events = session.attach(tx.clone(), last_seq, want_raw);
                    let raw = if want_raw {
                        session.raw_backlog_b64()
                    } else {
                        String::new()
                    };
                    let _ = tx.send(ServerMessage::Replay {
                        raw,
                        events,
                        seq: None,
                    });
                } else {
                    session.attach(tx.clone(), 0, false);
                }
            }
        }
        ClientMessage::Command {
            text,
            confirmed,
            ..
        } => {
            let s = if let Some(s) = active_opt {
                s
            } else {
                let new_s = state.create_session(None).map_err(|e| e.to_string())?;
                if let Some(ref tx) = tx_opt {
                    let (cols, rows) = new_s.get_size();
                    let actual_shell = new_s.shell.clone();
                    let _ = tx.send(ServerMessage::Ready {
                        session_id: new_s.id.clone(),
                        resumed: false,
                        cols,
                        rows,
                        shell: actual_shell,
                        hostname: state.hostname.clone(),
                        seq: Some(0),
                    });
                    new_s.attach(tx.clone(), 0, false);
                }
                *state.active_session.write().unwrap() = Some(new_s.clone());
                new_s
            };
            let rule = match_danger(&text);
            if let Some(ref r) = rule {
                if confirmed != Some(true) {
                    s.send_system(&format!(
                        "⛔ 已拦截危险命令(未确认):{}。命令未执行。",
                        r.message
                    ));
                    return Ok(());
                }
                s.send_system(&format!("⚠️ 危险命令已确认执行:{}", r.message));
            }
            s.write_command(&text);
        }
        ClientMessage::Stdin { data } => {
            if let Some(s) = active_opt {
                s.write_stdin(&data);
            }
        }
        ClientMessage::Resize { cols, rows } => {
            *state.pending_size.write().unwrap() = Some((cols, rows));
            let s = state.active_session.read().unwrap().clone().or(active_opt);
            if let Some(s) = s {
                s.resize(cols, rows);
            }
        }
        ClientMessage::Complete {
            token,
            text,
            cursor,
        } => {
            if let Some(s) = active_opt {
                s.complete(token, text, cursor);
            }
        }
        ClientMessage::Rename { session_id, name } => {
            if let Some(s) = state.get_session(&session_id) {
                s.rename(&name);
            }
        }
    }

    Ok(())
}

#[tauri::command]
pub fn get_settings() -> StoredSettings {
    read_settings()
}

#[tauri::command]
pub fn save_settings(data: serde_json::Value) -> StoredSettings {
    write_settings(data)
}

#[tauri::command]
pub fn get_danger_rules() -> Vec<DangerRule> {
    kissa_core::danger::get_danger_rules()
}

#[tauri::command]
pub fn check_user_avatar() -> bool {
    find_system_user_avatar().is_some()
}

#[tauri::command]
pub fn get_user_avatar() -> Option<String> {
    find_system_user_avatar().map(|a| a.to_data_url())
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> Vec<SessionSummary> {
    state.list_sessions()
}

#[tauri::command]
pub fn create_session(state: State<'_, AppState>) -> Result<SessionSummary, String> {
    let s = state.create_session(None).map_err(|e| e.to_string())?;
    Ok(s.summary())
}

#[tauri::command]
pub fn create_ssh_session(
    state: State<'_, AppState>,
    target: CreateSshSessionInput,
) -> Result<SessionSummary, String> {
    let ssh_target = if let Some(host) = target.host.filter(|h| !h.trim().is_empty()) {
        SshTarget {
            user: target.user.unwrap_or_default().trim().to_string(),
            host: host.trim().to_string(),
            port: target.port.unwrap_or(22),
        }
    } else if let Some(t) = target.target.filter(|t| !t.trim().is_empty()) {
        kissa_core::ssh::parse_ssh_target(&format!("ssh {}", t.trim()))
            .ok_or_else(|| "Invalid ssh target".to_string())?
    } else {
        return Err("Missing host or target".to_string());
    };
    kissa_core::ssh::validate_ssh_target(&ssh_target)?;
    kissa_core::ssh::record_ssh_host(&ssh_target);

    let s = state.create_session(Some(ssh_target)).map_err(|e| e.to_string())?;
    Ok(s.summary())
}

#[tauri::command]
pub fn close_session(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    state.dispose_session(&session_id);
    Ok(())
}

#[tauri::command]
pub fn list_ssh_hosts() -> Vec<SshHost> {
    kissa_core::ssh::list_ssh_hosts()
}

#[tauri::command]
pub fn record_ssh_host(host: SshHostInput) -> Result<Vec<SshHost>, String> {
    let target = SshTarget {
        user: host.user.unwrap_or_default().trim().to_string(),
        host: host.host.trim().to_string(),
        port: host.port.unwrap_or(22),
    };
    kissa_core::ssh::validate_ssh_target(&target)?;
    Ok(kissa_core::ssh::record_ssh_host(&target))
}

#[tauri::command]
pub fn remove_ssh_host(host: SshHostInput) -> Vec<SshHost> {
    let target = SshTarget {
        user: host.user.unwrap_or_default(),
        host: host.host,
        port: host.port.unwrap_or(22),
    };
    kissa_core::ssh::remove_ssh_host(&target)
}
