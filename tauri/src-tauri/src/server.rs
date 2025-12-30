// src-tauri/src/server.rs
use std::{net::SocketAddr, sync::Arc};

use axum::{
    extract::{ConnectInfo, State},
    http::{header, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use local_ip_address::local_ip;
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpListener;

use crate::{media, AppState, ServerReadyEvent};

#[derive(Clone)]
pub struct ServerState {
    pub app: AppHandle,
    token: String,
}

impl ServerState {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            token: random_token(),
        }
    }

    fn token(&self) -> &str {
        &self.token
    }
}

#[derive(Serialize, Clone)]
pub struct FrontendEvent {
    pub action: &'static str,
}

#[derive(Serialize, Clone)]
pub struct ActionResponse {
    pub ok: bool,
    pub action: &'static str,
}

#[derive(Serialize, Clone)]
pub struct AuthFailedEvent {
    pub reason: &'static str, // "missing" | "bad_format" | "forbidden" | "not_found"
    pub from: Option<String>,
    pub path: Option<String>,
}

#[derive(Deserialize)]
pub struct KeyPressBody {
    pub key: String,
}

fn random_token() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(32)
        .map(char::from)
        .collect()
}

fn detect_lan_ipv4() -> Result<String, String> {
    let ip = local_ip().map_err(|e| format!("failed to detect local ip: {e}"))?;
    match ip {
        std::net::IpAddr::V4(v4) => Ok(v4.to_string()),
        std::net::IpAddr::V6(_) => Err("detected IPv6 only; need IPv4 for QR".to_string()),
    }
}

fn emit_auth_failed(app: &AppHandle, reason: &'static str, from: Option<String>, path: Option<String>) {
    let _ = app.emit(
        "auth_failed",
        AuthFailedEvent {
            reason,
            from,
            path,
        },
    );
}

fn validate_bearer(expected_token: &str, value: &str) -> Result<(), &'static str> {
    // Accept "Bearer <token>" with flexible whitespace and case.
    let v = value.trim();
    let mut parts = v.split_whitespace();
    let Some(scheme) = parts.next() else { return Err("bad_format"); };
    let Some(token) = parts.next() else { return Err("bad_format"); };

    if !scheme.eq_ignore_ascii_case("bearer") {
        return Err("bad_format");
    }

    if token != expected_token {
        return Err("forbidden");
    }

    Ok(())
}

async fn auth_middleware(
    State(state): State<Arc<ServerState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let from = Some(addr.ip().to_string());
    let path = Some(req.uri().path().to_string());

    let Some(hv) = req.headers().get(header::AUTHORIZATION) else {
        emit_auth_failed(&state.app, "missing", from, path);
        return StatusCode::UNAUTHORIZED.into_response();
    };

    let Ok(hv) = hv.to_str() else {
        emit_auth_failed(&state.app, "bad_format", from, path);
        return StatusCode::UNAUTHORIZED.into_response();
    };

    if let Err(reason) = validate_bearer(state.token(), hv) {
        emit_auth_failed(&state.app, reason, from, path);
        return StatusCode::FORBIDDEN.into_response();
    }

    next.run(req).await
}

async fn emit_and_run(
    state: Arc<ServerState>,
    action: &'static str,
    job: fn() -> Result<(), String>,
) -> Json<ActionResponse> {
    let _ = state.app.emit("remote_action", FrontendEvent { action });

    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = job() {
            eprintln!("{action} failed: {e}");
        }
    });

    Json(ActionResponse { ok: true, action })
}

async fn play_pause(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "play_pause", media::play_pause).await
}

async fn next_track(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "next", media::next_track).await
}

async fn prev_track(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "prev", media::prev_track).await
}

async fn volume_up(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "volume_up", media::volume_up).await
}

async fn volume_down(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "volume_down", media::volume_down).await
}

async fn volume_mute(State(state): State<Arc<ServerState>>) -> Json<ActionResponse> {
    emit_and_run(state, "mute", media::volume_mute).await
}

async fn press_key(
    State(state): State<Arc<ServerState>>,
    Json(body): Json<KeyPressBody>,
) -> Result<Json<ActionResponse>, StatusCode> {
    let key = body.key.trim();
    if key.is_empty() || key.len() > 32 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let key = key.to_string();
    let _ = state.app.emit("remote_action", FrontendEvent { action: "keypress" });

    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = media::keypress_any(&key) {
            eprintln!("keypress failed: {e}");
        }
    });

    Ok(Json(ActionResponse {
        ok: true,
        action: "keypress",
    }))
}

async fn not_found(
    State(state): State<Arc<ServerState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<axum::body::Body>,
) -> impl IntoResponse {
    emit_auth_failed(
        &state.app,
        "not_found",
        Some(addr.ip().to_string()),
        Some(req.uri().path().to_string()),
    );
    StatusCode::NOT_FOUND
}

async fn bind_first_available(ports: &[u16]) -> Result<(TcpListener, SocketAddr), std::io::Error> {
    for &port in ports {
        let addr: SocketAddr = format!("0.0.0.0:{port}").parse().unwrap();
        if let Ok(listener) = TcpListener::bind(addr).await {
            return Ok((listener, addr));
        }
    }

    Err(std::io::Error::new(
        std::io::ErrorKind::AddrInUse,
        "no available ports",
    ))
}

pub async fn run_http_server(
    state: Arc<ServerState>,
    app_state: AppState,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let protected = Router::new()
        .route("/play_pause", post(play_pause))
        .route("/next", post(next_track))
        .route("/prev", post(prev_track))
        .route("/volume/up", post(volume_up))
        .route("/volume/down", post(volume_down))
        .route("/volume/mute", post(volume_mute))
        .route("/keypress", post(press_key))
        .layer(axum::middleware::from_fn_with_state(state.clone(), auth_middleware));

    let router = protected
        .fallback(not_found)
        .with_state(state.clone());

    let candidates: [u16; 6] = [5421, 5422, 5423, 5424, 5425, 5426];
    let (listener, bound_addr) = bind_first_available(&candidates).await?;

    let lan_ip = detect_lan_ipv4().unwrap_or_else(|e| {
        eprintln!("{e}");
        "127.0.0.1".to_string()
    });

    let url = format!("http://{lan_ip}:{}", bound_addr.port());
    let device_name = std::env::consts::OS.to_string();

    let ready = ServerReadyEvent {
        url: url.clone(),
        port: bound_addr.port(),
        token: state.token().to_string(),
        device_name,
    };

    *app_state.server_ready.lock().unwrap() = Some(ready.clone());
    let _ = state.app.emit("server_ready", ready);

    println!(
        "HTTP server listening on http://0.0.0.0:{} (LAN URL: {})",
        bound_addr.port(),
        url
    );
    println!("Auth bearer token: {}", state.token());

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}