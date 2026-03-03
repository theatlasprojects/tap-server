// src-tauri/src/lib.rs
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::Manager;

mod media;
mod server;

#[derive(Clone, Serialize)]
pub struct ServerReadyEvent {
    pub url: String,
    pub port: u16,
    pub token: String,
    pub device_name: String,
}

#[derive(Default)]
pub struct AppStateInner {
    pub server_ready: Mutex<Option<ServerReadyEvent>>,
}

pub type AppState = Arc<AppStateInner>;

#[tauri::command]
fn get_server_ready(state: tauri::State<'_, AppState>) -> Option<ServerReadyEvent> {
    state.server_ready.lock().unwrap().clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state: AppState = Arc::new(AppStateInner::default());

    tauri::Builder::default()
        .manage(app_state.clone())
        .invoke_handler(tauri::generate_handler![get_server_ready])
        .setup(|app| {
            let handle = app.handle().clone();

            let app_state = app.state::<AppState>().inner().clone();
            let server_state = Arc::new(server::ServerState::new(handle));

            tauri::async_runtime::spawn(async move {
                if let Err(e) = server::run_http_server(server_state, app_state).await {
                    eprintln!("HTTP server crashed: {e}");
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}