//! Sessions endpoints matching server/src/index.ts.

use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use kissa_core::protocol::SshTarget;
use kissa_core::ssh::{parse_ssh_target, record_ssh_host, validate_ssh_target};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct CreateSessionReq {
    #[serde(default)]
    pub r#type: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub shell: Option<String>,
}

pub async fn get_sessions(State(state): State<AppState>) -> Response {
    Json(state.list_sessions()).into_response()
}

pub async fn post_session(
    State(state): State<AppState>,
    body: Option<Json<CreateSessionReq>>,
) -> Response {
    let body = body.map(|b| b.0).unwrap_or(CreateSessionReq {
        r#type: None,
        target: None,
        user: None,
        host: None,
        port: None,
        shell: None,
    });

    if body.r#type.as_deref() == Some("ssh") {
        let mut ssh_target: Option<SshTarget> = None;
        if let Some(host) = body.host.filter(|h| !h.trim().is_empty()) {
            ssh_target = Some(SshTarget {
                user: body.user.unwrap_or_default(),
                host: host.trim().to_string(),
                port: body.port.unwrap_or(22),
            });
        } else if let Some(target) = body.target.filter(|t| !t.trim().is_empty()) {
            ssh_target = parse_ssh_target(&format!("ssh {}", target.trim()));
        }

        let Some(target) = ssh_target else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "invalid ssh target" })),
            )
                .into_response();
        };

        if let Err(err) = validate_ssh_target(&target) {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": err })),
            )
                .into_response();
        }

        record_ssh_host(&target);
        match state.create_session_with_shell(Some(target), body.shell) {
            Ok(session) => (StatusCode::CREATED, Json(session.summary())).into_response(),
            Err(err) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": err.to_string() })),
            )
                .into_response(),
        }
    } else {
        match state.create_session_with_shell(None, body.shell) {
            Ok(session) => (StatusCode::CREATED, Json(session.summary())).into_response(),
            Err(err) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": err.to_string() })),
            )
                .into_response(),
        }
    }
}

pub async fn delete_session(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if state.dispose_session(&id) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        )
            .into_response()
    }
}
