//! SSH hosts history endpoints matching server/src/index.ts.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use kissa_core::protocol::SshTarget;
use kissa_core::ssh::{list_ssh_hosts, record_ssh_host, remove_ssh_host, validate_ssh_target};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SshHostReq {
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
}

pub async fn get_ssh_hosts() -> Response {
    Json(list_ssh_hosts()).into_response()
}

pub async fn post_ssh_host(Json(body): Json<SshHostReq>) -> Response {
    let Some(host) = body.host.filter(|h| !h.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "host required" })),
        )
            .into_response();
    };

    let target = SshTarget {
        user: body.user.unwrap_or_default().trim().to_string(),
        host: host.trim().to_string(),
        port: body.port.unwrap_or(22),
    };

    if let Err(msg) = validate_ssh_target(&target) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response();
    }

    let list = record_ssh_host(&target);
    Json(list).into_response()
}

pub async fn delete_ssh_host(Json(body): Json<SshHostReq>) -> Response {
    let Some(host) = body.host.filter(|h| !h.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "host required" })),
        )
            .into_response();
    };

    let target = SshTarget {
        user: body.user.unwrap_or_default(),
        host,
        port: body.port.unwrap_or(22),
    };

    let list = remove_ssh_host(&target);
    Json(list).into_response()
}
