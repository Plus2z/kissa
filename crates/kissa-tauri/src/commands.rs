//! Tauri IPC commands for Kissa desktop app.

use crate::state::AppState;
use kissa_core::avatar::{find_system_user_avatar, SystemAvatar};
use kissa_core::danger::DangerRule;
use kissa_core::manager::check_danger_command;
use kissa_core::protocol::{ClientMessage, ServerMessage, SshTarget};
use kissa_core::session::{Session, SessionSummary};
use kissa_core::shell::{list_available_shells, ShellInfo};
use kissa_core::ssh::{validate_ssh_target, SshHost};
use kissa_core::storage::{read_settings, write_settings, StoredSettings};
use serde::Deserialize;
use std::sync::OnceLock;
use tauri::ipc::Channel;
use tauri::{Manager, State};
use tokio::sync::{mpsc, oneshot};

static SYSTEM_AVATAR: OnceLock<Option<SystemAvatar>> = OnceLock::new();
static SYSTEM_AVATAR_DATA_URL: OnceLock<Option<String>> = OnceLock::new();

fn cached_system_avatar() -> &'static Option<SystemAvatar> {
    SYSTEM_AVATAR.get_or_init(find_system_user_avatar)
}

fn ensure_active_session(
    state: &AppState,
    active_opt: Option<Session>,
    tx_opt: &Option<mpsc::UnboundedSender<ServerMessage>>,
) -> Result<Session, String> {
    if let Some(s) = active_opt {
        return Ok(s);
    }
    if let Some(s) = state
        .active_session
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return Ok(s);
    }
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
            name: new_s.name(),
            seq: Some(0),
        });
        new_s.attach(tx.clone(), 0, false);
    }
    *state
        .active_session
        .write()
        .unwrap_or_else(|e| e.into_inner()) = Some(new_s.clone());
    Ok(new_s)
}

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
    *state.client_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    if let Some(prev_cancel) = state
        .broadcast_cancel
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .replace(cancel_tx)
    {
        let _ = prev_cancel.send(());
    }

    let mut ev_rx = state.subscribe_events();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut cancel_rx => break,
                res = ev_rx.recv() => {
                    match res {
                        Ok(msg) => {
                            if tx.send(msg).is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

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
    let active_opt = state
        .active_session
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let tx_opt = state
        .client_tx
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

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

            if let Some((cols, rows)) =
                *state.pending_size.read().unwrap_or_else(|e| e.into_inner())
            {
                session.resize(cols, rows);
            }

            let resumed = session_id.as_deref() == Some(&session.id);
            *state
                .active_session
                .write()
                .unwrap_or_else(|e| e.into_inner()) = Some(session.clone());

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
                    name: session.name(),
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
            let s = ensure_active_session(state.inner(), active_opt, &tx_opt)?;
            if !check_danger_command(&s, &text, confirmed) {
                return Ok(());
            }
            s.write_command(&text);
        }
        ClientMessage::Stdin { data } => {
            let s = ensure_active_session(state.inner(), active_opt, &tx_opt)?;
            s.write_stdin(&data);
        }
        ClientMessage::Resize { cols, rows } => {
            *state
                .pending_size
                .write()
                .unwrap_or_else(|e| e.into_inner()) = Some((cols, rows));
            let s = state
                .active_session
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .or(active_opt);
            if let Some(s) = s {
                s.resize(cols, rows);
            }
        }
        ClientMessage::Complete {
            token,
            text,
            cursor,
        } => {
            let s = ensure_active_session(state.inner(), active_opt, &tx_opt)?;
            s.complete(token, text, cursor);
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
    cached_system_avatar().is_some()
}

#[tauri::command]
pub fn get_user_avatar() -> Option<String> {
    SYSTEM_AVATAR_DATA_URL
        .get_or_init(|| cached_system_avatar().as_ref().map(|a| a.to_data_url()))
        .clone()
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>) -> Vec<SessionSummary> {
    state.list_sessions()
}

#[tauri::command]
pub fn create_session(
    state: State<'_, AppState>,
    shell: Option<String>,
) -> Result<SessionSummary, String> {
    let s = state
        .create_session_with_shell(None, shell)
        .map_err(|e| e.to_string())?;
    Ok(s.summary())
}

#[tauri::command]
pub fn list_shells() -> Vec<ShellInfo> {
    list_available_shells()
}

#[tauri::command]
pub fn send_desktop_notification(
    title: String,
    body: String,
    urgency: Option<String>,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let urg = match urgency.as_deref() {
            Some("critical") => "critical",
            Some("low") => "low",
            _ => "normal",
        };
        let _ = std::process::Command::new("notify-send")
            .args([
                "--app-name=Kissa",
                &format!("--urgency={}", urg),
                "--expire-time=5000",
                &title,
                &body,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = urgency;
        let escaped_title = title.replace('\\', "\\\\").replace('"', "\\\"");
        let escaped_body = body.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            escaped_body, escaped_title
        );
        let _ = std::process::Command::new("osascript")
            .args(["-e", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (title, body, urgency);
    }
    Ok(())
}

#[tauri::command]
pub fn focus_main_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn create_ssh_session(
    state: State<'_, AppState>,
    target: CreateSshSessionInput,
) -> Result<SessionSummary, String> {
    let ssh_target = if let Some(host) = target.host.filter(|h| !h.trim().is_empty()) {
        SshTarget {
            user: target.user.unwrap_or_default(),
            host: host.trim().to_string(),
            port: target.port.unwrap_or(22),
        }
    } else if let Some(t) = target.target.filter(|t| !t.trim().is_empty()) {
        kissa_core::ssh::parse_ssh_target(&format!("ssh {}", t.trim()))
            .ok_or_else(|| "Invalid ssh target".to_string())?
    } else {
        return Err("Missing host or target".to_string());
    };
    validate_ssh_target(&ssh_target)?;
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
pub fn record_ssh_host(host: SshHostInput) -> Vec<SshHost> {
    let target = SshTarget {
        user: host.user.unwrap_or_default(),
        host: host.host,
        port: host.port.unwrap_or(22),
    };
    kissa_core::ssh::record_ssh_host(&target)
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
