//! kissa-server entrypoint: Axum HTTP & WebSocket headless server.

mod auth;
mod routes;
mod state;
mod ws;

use auth::auth_middleware;
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware;
use axum::response::IntoResponse;
use axum::routing::{delete, get};
use axum::{Json, Router};
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;

use tower::ServiceExt;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};

#[tokio::main]
async fn main() -> Result<(), anyhow::Error> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "kissa_server=info,tower_http=info".into()),
        )
        .init();

    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7788);
    let addr: SocketAddr = format!("{}:{}", host, port).parse()?;
    let (auth_token, auto_generated) = auth::init_auth_token(addr.ip().is_loopback());

    let state = AppState::new();

    let web_dist_candidates = [
        PathBuf::from("web/dist"),
        PathBuf::from("../../web/dist"),
        PathBuf::from("../web/dist"),
    ];

    let mut dist_found = None;
    for cand in &web_dist_candidates {
        if cand.exists() {
            dist_found = Some(cand.clone());
            break;
        }
    }

    if let Some(ref dist) = dist_found {
        tracing::info!("Serving static files from {}", dist.display());
    }

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(
            |origin: &HeaderValue, parts: &axum::http::request::Parts| {
                let Ok(origin_str) = origin.to_str() else {
                    return false;
                };
                let host_header = parts
                    .headers
                    .get(header::HOST)
                    .and_then(|v| v.to_str().ok());
                auth::is_origin_allowed(origin_str, host_header)
            },
        ))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::HEAD,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("x-kissa-token"),
            HeaderName::from_static("x-liminal-token"),
        ]);

    let dist_for_fallback = dist_found.clone();
    let app = Router::new()
        .route("/ws", get(ws::ws_handler))
        .route(
            "/api/settings",
            get(routes::settings::get_settings).put(routes::settings::put_settings),
        )
        .route("/api/user-avatar", get(routes::avatar::get_user_avatar))
        .route("/api/danger-rules", get(routes::danger::get_danger))
        .route(
            "/api/sessions",
            get(routes::sessions::get_sessions).post(routes::sessions::post_session),
        )
        .route("/api/sessions/{id}", delete(routes::sessions::delete_session))
        .route(
            "/api/ssh-hosts",
            get(routes::ssh_hosts::get_ssh_hosts)
                .post(routes::ssh_hosts::post_ssh_host)
                .delete(routes::ssh_hosts::delete_ssh_host),
        )
        .fallback(move |req: axum::extract::Request| {
            let dist = dist_for_fallback.clone();
            async move {
                let path = req.uri().path();
                if path.starts_with("/api/") || path == "/api" || path.starts_with("/ws") {
                    return (
                        StatusCode::NOT_FOUND,
                        Json(serde_json::json!({ "error": "no such route" })),
                    )
                        .into_response();
                }

                if let Some(dist) = dist {
                    let index = dist.join("index.html");
                    let serve_dir = ServeDir::new(&dist).fallback(ServeFile::new(index));
                    match serve_dir.oneshot(req).await {
                        Ok(res) => return res.into_response(),
                        Err(e) => {
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                format!("Static file error: {}", e),
                            )
                                .into_response();
                        }
                    }
                }

                (StatusCode::NOT_FOUND, "Not Found").into_response()
            }
        })
        .layer(middleware::from_fn(auth_middleware))
        .layer(cors)
        .with_state(state.clone());

    tracing::info!("kissa-server listening on ws://{}:{}/ws", host, port);
    if auto_generated {
        tracing::warn!(
            "Non-loopback bind without KISSA_AUTH_TOKEN; generated ephemeral auth token. Access via http://{}:{}/?token={}",
            host,
            port,
            auth_token
        );
    } else if auth_token.is_empty() {
        tracing::info!(
            "Loopback mode with same-origin enforcement; set KISSA_AUTH_TOKEN before exposing externally."
        );
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    let state_for_shutdown = state.clone();

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let ctrl_c = async {
                tokio::signal::ctrl_c()
                    .await
                    .expect("failed to install Ctrl+C handler");
            };

            #[cfg(unix)]
            let terminate = async {
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("failed to install signal handler")
                    .recv()
                    .await;
            };

            #[cfg(not(unix))]
            let terminate = std::future::pending::<()>();

            tokio::select! {
                _ = ctrl_c => {},
                _ = terminate => {},
            }

            tracing::info!("Shutting down active sessions...");
            state_for_shutdown.shutdown_all();
        })
        .await?;

    Ok(())
}
