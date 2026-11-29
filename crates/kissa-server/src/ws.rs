//! WebSocket /ws endpoint matching server/src/index.ts.

use crate::state::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use kissa_core::manager::check_danger_command;
use kissa_core::protocol::{ClientMessage, ServerMessage};
use kissa_core::session::Session;
use tokio::sync::mpsc;


pub async fn ws_handler(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let (mut ws_sender, mut ws_receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<ServerMessage>();

    // Forward ServerMessages to WebSocket client
    tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg) {
                if ws_sender.send(Message::Text(json.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let mut session: Option<Session> = None;
    let hostname = nix::unistd::gethostname()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|_| "localhost".to_string());

    let state_for_detach = state.clone();

    let mut ev_rx = state.subscribe_events();
    let tx_events = tx.clone();
    let ev_forward_handle = tokio::spawn(async move {
        loop {
            match ev_rx.recv().await {
                Ok(msg) => {
                    if tx_events.send(msg).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    while let Some(Ok(msg)) = ws_receiver.next().await {
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Binary(b) => String::from_utf8_lossy(&b).to_string(),
            Message::Close(_) => break,
            _ => continue,
        };

        let client_msg: ClientMessage = match serde_json::from_str(&text) {
            Ok(m) => m,
            Err(_) => continue,
        };

        match client_msg {
            ClientMessage::Attach {
                session_id,
                last_seq,
                want_raw,
            } => {
                if session.is_some() {
                    continue;
                }
                let existing = session_id.as_deref().and_then(|sid| state.get_session(sid));
                if let Some(existing_session) = existing {
                    let sid = existing_session.id.clone();
                    let (cols, rows) = existing_session.get_size();
                    let actual_shell = existing_session.shell.clone();

                    let _ = tx.send(ServerMessage::Ready {
                        session_id: sid,
                        resumed: true,
                        cols,
                        rows,
                        shell: actual_shell,
                        hostname: hostname.clone(),
                        name: existing_session.name(),
                        seq: Some(0),
                    });

                    let missed = existing_session.attach(tx.clone(), last_seq, want_raw);
                    let raw_backlog = if want_raw {
                        existing_session.raw_backlog_b64()
                    } else {
                        String::new()
                    };

                    let _ = tx.send(ServerMessage::Replay {
                        raw: raw_backlog,
                        events: missed,
                        seq: None,
                    });

                    session = Some(existing_session);
                } else {
                    match state.create_session(None) {
                        Ok(new_session) => {
                            let sid = new_session.id.clone();
                            let (cols, rows) = new_session.get_size();
                            let actual_shell = new_session.shell.clone();

                            let _ = tx.send(ServerMessage::Ready {
                                session_id: sid,
                                resumed: false,
                                cols,
                                rows,
                                shell: actual_shell,
                                hostname: hostname.clone(),
                                name: new_session.name(),
                                seq: Some(0),
                            });

                            new_session.attach(tx.clone(), 0, false);
                            session = Some(new_session);
                        }
                        Err(e) => {
                            let _ = tx.send(ServerMessage::System {
                                text: format!("创建终端会话失败: {}", e),
                                seq: None,
                            });
                        }
                    }
                }
            }
            ClientMessage::Command {
                text,
                client_msg_id: _,
                confirmed,
            } => {
                let Some(s) = ensure_session(&mut session, &state, &tx, &hostname) else {
                    continue;
                };
                if !check_danger_command(s, &text, confirmed) {
                    continue;
                }
                s.write_command(&text);
            }
            ClientMessage::Stdin { data } => {
                if let Some(s) = ensure_session(&mut session, &state, &tx, &hostname) {
                    s.write_stdin(&data);
                }
            }
            ClientMessage::Resize { cols, rows } => {
                if let Some(s) = ensure_session(&mut session, &state, &tx, &hostname) {
                    s.resize(cols, rows);
                }
            }
            ClientMessage::Complete {
                token,
                text,
                cursor,
            } => {
                if let Some(s) = ensure_session(&mut session, &state, &tx, &hostname) {
                    s.complete(token, text, cursor);
                }
            }
            ClientMessage::Rename { session_id, name } => {
                if let Some(s) = state.get_session(&session_id) {
                    s.rename(&name);
                }
            }
        }
    }

    ev_forward_handle.abort();

    if let Some(s) = session {
        s.detach(move |sid| {
            state_for_detach.dispose_session(&sid);
        });
    }
}

fn ensure_session<'a>(
    session: &'a mut Option<Session>,
    state: &AppState,
    tx: &mpsc::UnboundedSender<ServerMessage>,
    hostname: &str,
) -> Option<&'a Session> {
    if session.is_none() {
        match state.create_session(None) {
            Ok(new_session) => {
                let sid = new_session.id.clone();
                let (cols, rows) = new_session.get_size();
                let actual_shell = new_session.shell.clone();
                let _ = tx.send(ServerMessage::Ready {
                    session_id: sid,
                    resumed: false,
                    cols,
                    rows,
                    shell: actual_shell,
                    hostname: hostname.to_string(),
                    name: new_session.name(),
                    seq: Some(0),
                });
                new_session.attach(tx.clone(), 0, false);
                *session = Some(new_session);
            }
            Err(e) => {
                let _ = tx.send(ServerMessage::System {
                    text: format!("创建终端会话失败: {}", e),
                    seq: None,
                });
                return None;
            }
        }
    }
    session.as_ref()
}
