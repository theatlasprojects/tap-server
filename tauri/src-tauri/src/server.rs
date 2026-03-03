// src-tauri/src/server.rs
use std::{
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
};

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
    token: Arc<Mutex<String>>,
    paired_ip: Arc<Mutex<Option<IpAddr>>>,
}

impl ServerState {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            token: Arc::new(Mutex::new(random_token())),
            paired_ip: Arc::new(Mutex::new(None)),
        }
    }

    fn token(&self) -> String {
        self.token.lock().unwrap().clone()
    }

    fn is_paired(&self) -> bool {
        self.paired_ip.lock().unwrap().is_some()
    }

    fn paired_ip(&self) -> Option<IpAddr> {
        *self.paired_ip.lock().unwrap()
    }

    fn set_paired_ip(&self, ip: IpAddr) {
        *self.paired_ip.lock().unwrap() = Some(ip);
    }

    fn clear_pairing_and_rotate_token(&self) -> String {
        *self.paired_ip.lock().unwrap() = None;
        let new_token = random_token();
        *self.token.lock().unwrap() = new_token.clone();
        new_token
    }
}

#[derive(Clone)]
pub struct HttpCtx {
    pub server: Arc<ServerState>,
    pub app_state: AppState,
}

#[derive(Serialize, Clone)]
pub struct FrontendEvent {
    pub action: &'static str,
    pub detail: Option<String>,
}

#[derive(Serialize, Clone)]
pub struct ActionResponse {
    pub ok: bool,
    pub action: &'static str,
}

#[derive(Serialize, Clone)]
pub struct AuthFailedEvent {
    pub reason: &'static str, // "missing" | "bad_format" | "forbidden" | "not_found" | "not_paired" | "paired_to_other"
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

/// Pairing rules:
/// - POST /pair: requires Bearer token from QR. If not already paired, binds pairing to request IP.
/// - After paired: ALL endpoints (including /unpair) accept requests ONLY from paired IP, no token.
/// - POST /unpair: from paired IP clears pairing + rotates token (so QR changes).
async fn pairing_middleware(
    State(state): State<Arc<ServerState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let from_ip = addr.ip();
    let path_str = req.uri().path().to_string();

    if let Some(paired) = state.paired_ip() {
        if from_ip != paired {
            emit_auth_failed(
                &state.app,
                "paired_to_other",
                Some(from_ip.to_string()),
                Some(path_str),
            );
            return StatusCode::FORBIDDEN.into_response();
        }
        return next.run(req).await;
    }

    if path_str != "/pair" {
        emit_auth_failed(
            &state.app,
            "not_paired",
            Some(from_ip.to_string()),
            Some(path_str),
        );
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let Some(hv) = req.headers().get(header::AUTHORIZATION) else {
        emit_auth_failed(&state.app, "missing", Some(from_ip.to_string()), Some(path_str));
        return StatusCode::UNAUTHORIZED.into_response();
    };

    let Ok(hv) = hv.to_str() else {
        emit_auth_failed(&state.app, "bad_format", Some(from_ip.to_string()), Some(path_str));
        return StatusCode::UNAUTHORIZED.into_response();
    };

    if let Err(reason) = validate_bearer(&state.token(), hv) {
        emit_auth_failed(&state.app, reason, Some(from_ip.to_string()), Some(path_str));
        return StatusCode::FORBIDDEN.into_response();
    }

    next.run(req).await
}

async fn emit_and_run(
    state: Arc<ServerState>,
    action: &'static str,
    detail: Option<String>,
    job: fn() -> Result<(), String>,
) -> Json<ActionResponse> {
    let _ = state.app.emit("remote_action", FrontendEvent { action, detail });

    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = job() {
            eprintln!("{action} failed: {e}");
        }
    });

    Json(ActionResponse { ok: true, action })
}

async fn play_pause(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "play_pause", None, media::play_pause).await
}

async fn next_track(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "next", None, media::next_track).await
}

async fn prev_track(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "prev", None, media::prev_track).await
}

async fn volume_up(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "volume_up", None, media::volume_up).await
}

async fn volume_down(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "volume_down", None, media::volume_down).await
}

async fn volume_mute(State(ctx): State<HttpCtx>) -> Json<ActionResponse> {
    emit_and_run(ctx.server.clone(), "mute", None, media::volume_mute).await
}

async fn press_key(
    State(ctx): State<HttpCtx>,
    Json(body): Json<KeyPressBody>,
) -> Result<Json<ActionResponse>, StatusCode> {
    let key = body.key.trim();
    if key.is_empty() || key.len() > 32 {
        return Err(StatusCode::BAD_REQUEST);
    }

    let key = key.to_string();
    let _ = ctx.server.app.emit(
        "remote_action",
        FrontendEvent {
            action: "keypress",
            detail: Some(key.clone()),
        },
    );

    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = media::keypress_any(&key) {
            eprintln!("keypress failed: {e}");
        }
    });

    Ok(Json(ActionResponse { ok: true, action: "keypress" }))
}

async fn pair(
    State(ctx): State<HttpCtx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Result<Json<ActionResponse>, StatusCode> {
    if ctx.server.is_paired() {
        return Err(StatusCode::CONFLICT);
    }

    let ip = addr.ip();
    ctx.server.set_paired_ip(ip);

    let _ = ctx.server.app.emit(
        "remote_action",
        FrontendEvent {
            action: "paired",
            detail: Some(ip.to_string()),
        },
    );

    Ok(Json(ActionResponse { ok: true, action: "paired" }))
}

async fn unpair(
    State(ctx): State<HttpCtx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> Result<Json<ActionResponse>, StatusCode> {
    let ip = addr.ip();
    let new_token = ctx.server.clear_pairing_and_rotate_token();

    // Re-emit server_ready with updated token so the desktop UI QR refreshes.
    let current_ready = ctx.app_state.server_ready.lock().unwrap().clone();
    if let Some(mut ready) = current_ready {
        ready.token = new_token;
        *ctx.app_state.server_ready.lock().unwrap() = Some(ready.clone());
        let _ = ctx.server.app.emit("server_ready", ready);
    }

    let _ = ctx.server.app.emit(
        "remote_action",
        FrontendEvent {
            action: "unpaired",
            detail: Some(ip.to_string()),
        },
    );

    Ok(Json(ActionResponse { ok: true, action: "unpaired" }))
}

async fn not_found(
    State(ctx): State<HttpCtx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<axum::body::Body>,
) -> impl IntoResponse {
    emit_auth_failed(
        &ctx.server.app,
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

pub fn reset_pairing(state: &Arc<ServerState>, app_state: &AppState) -> Option<ServerReadyEvent> {
    let new_token = state.clear_pairing_and_rotate_token();

    let mut guard = app_state.server_ready.lock().unwrap();
    let ready = guard.clone()?;
    let updated = ServerReadyEvent {
        url: ready.url.clone(),
        port: ready.port,
        token: new_token,
        device_name: ready.device_name.clone(),
    };

    *guard = Some(updated.clone());
    let _ = state.app.emit("server_ready", updated.clone());

    let _ = state.app.emit(
        "remote_action",
        FrontendEvent {
            action: "reset_pairing",
            detail: None,
        },
    );

    Some(updated)
}

pub async fn run_http_server(
    state: Arc<ServerState>,
    app_state: AppState,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let ctx = HttpCtx {
        server: state.clone(),
        app_state: app_state.clone(),
    };

    let router = Router::new()
        .route("/pair", post(pair))
        .route("/unpair", post(unpair))
        .route("/play_pause", post(play_pause))
        .route("/next", post(next_track))
        .route("/prev", post(prev_track))
        .route("/volume/up", post(volume_up))
        .route("/volume/down", post(volume_down))
        .route("/volume/mute", post(volume_mute))
        .route("/keypress", post(press_key))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            pairing_middleware,
        ))
        .fallback(not_found)
        .with_state(ctx);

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
        token: state.token(),
        device_name,
    };

    *app_state.server_ready.lock().unwrap() = Some(ready.clone());
    let _ = state.app.emit("server_ready", ready);

    println!(
        "HTTP server listening on http://0.0.0.0:{} (LAN URL: {})",
        bound_addr.port(),
        url
    );

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}