//! Danger rules endpoint for kissa-server.

use axum::Json;
use kissa_core::danger::{get_danger_rules, DangerRule};

pub async fn get_danger() -> Json<Vec<DangerRule>> {
    Json(get_danger_rules())
}
