#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod state;

use state::AppState;

fn main() {
    // WebKitGTK DMA-BUF rendering glitch protection on Linux
    std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");

    tracing_subscriber::fmt::init();

    let state = AppState::new();

    let state_clone = state.clone();

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::session_subscribe,
            commands::send_client_message,
            commands::get_settings,
            commands::save_settings,
            commands::get_danger_rules,
            commands::check_user_avatar,
            commands::get_user_avatar,
            commands::list_sessions,
            commands::create_session,
            commands::create_ssh_session,
            commands::close_session,
            commands::list_shells,
            commands::send_desktop_notification,
            commands::focus_main_window,
            commands::list_ssh_hosts,
            commands::record_ssh_host,
            commands::remove_ssh_host,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |_app_handle, event| match event {
            tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. } => {
                state_clone.shutdown_all();
            }
            tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::Destroyed,
                ..
            } => {
                state_clone.shutdown_all();
            }
            _ => {}
        });
}
