//! Route for listing available shells.

use axum::response::{IntoResponse, Response};
use axum::Json;

pub async fn get_shells() -> Response {
    Json(kissa_core::shell::list_available_shells()).into_response()
}
