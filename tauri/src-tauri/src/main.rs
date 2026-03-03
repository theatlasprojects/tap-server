// src-tauri/src/main.rs
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

#[tauri::command]
fn reset_pairing(
    app_state: tauri::State<'_, AppState>,
    server_state: tauri::State<'_, Arc<server::ServerState>>,
) -> Option<ServerReadyEvent> {
    server::reset_pairing(server_state.inner(), app_state.inner())
}

fn main() {
    let app_state: AppState = Arc::new(AppStateInner::default());

    tauri::Builder::default()
        .manage(app_state.clone())
        .setup(|app| {
            let handle = app.handle().clone();
            let server_state = Arc::new(server::ServerState::new(handle));

            // Make ServerState accessible to commands (reset button).
            app.manage(server_state.clone());

            let app_state = app.state::<AppState>().inner().clone();

            tauri::async_runtime::spawn(async move {
                if let Err(e) = server::run_http_server(server_state, app_state).await {
                    eprintln!("HTTP server crashed: {e}");
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![get_server_ready, reset_pairing])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}