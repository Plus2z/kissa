//! kissa-server entrypoint: Axum HTTP & WebSocket headless server.

mod auth;
mod routes;
mod state;
mod ws;

use auth::auth_middleware;
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::IntoResponse;
use axum::routing::{delete, get};
use axum::{Json, Router};
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;

use tower::ServiceExt;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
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

    let serve_dir = dist_found.map(|dist| {
        let index = dist.join("index.html");
        ServeDir::new(dist).fallback(ServeFile::new(index))
    });

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(
            |origin: &HeaderValue, req_parts: &axum::http::request::Parts| {
                let Ok(origin_str) = origin.to_str() else {
                    return false;
                };
                let host_header = req_parts
                    .headers
                    .get(header::HOST)
                    .and_then(|v| v.to_str().ok());
                auth::is_allowed_origin(origin_str, host_header)
            },
        ))
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/ws", get(ws::ws_handler))
        .route(
            "/api/settings",
            get(routes::settings::get_settings).put(routes::settings::put_settings),
        )
        .route("/api/user-avatar", get(routes::avatar::get_user_avatar))
        .route("/api/danger-rules", get(routes::danger::get_danger))
        .route("/api/shells", get(routes::shells::get_shells))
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
            let serve_dir = serve_dir.clone();
            async move {
                let path = req.uri().path();
                if path.starts_with("/api/") || path == "/api" || path.starts_with("/ws") {
                    return (
                        StatusCode::NOT_FOUND,
                        Json(serde_json::json!({ "error": "no such route" })),
                    )
                        .into_response();
                }

                if let Some(serve_dir) = serve_dir {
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
    let addr: SocketAddr = format!("{}:{}", host, port).parse()?;
    tracing::info!("kissa-server listening on ws://{}:{}/ws", host, port);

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
