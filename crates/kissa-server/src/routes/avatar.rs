//! Avatar endpoint matching server/src/index.ts.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use kissa_core::avatar::find_system_user_avatar;

pub async fn get_user_avatar() -> Response {
    if let Some(avatar) = find_system_user_avatar() {
        ([(header::CONTENT_TYPE, avatar.content_type)], avatar.data).into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}
