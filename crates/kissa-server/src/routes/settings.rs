use axum::http::StatusCode;
use axum::Json;
use kissa_core::storage::{read_settings, write_settings, StoredSettings};

pub async fn get_settings() -> Json<StoredSettings> {
    Json(read_settings())
}

pub async fn put_settings(Json(payload): Json<serde_json::Value>) -> StatusCode {
    write_settings(payload);
    StatusCode::NO_CONTENT
}
