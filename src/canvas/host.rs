//! Canvas Host
//!
//! HTTP/WebSocket server for serving the canvas UI and handling real-time
//! communication between agents and UI clients.

use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info, trace, warn};

use crate::canvas::types::*;
use crate::canvas::CanvasManager;

/// The canvas host server
pub struct CanvasHost {
    config: CanvasHostConfig,
    server_handle: Option<tokio::task::JoinHandle<()>>,
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl CanvasHost {
    /// Create a new canvas host with the given configuration
    pub fn new(config: CanvasHostConfig) -> Self {
        Self {
            config,
            server_handle: None,
            shutdown_tx: None,
        }
    }

    /// Start the canvas HTTP/WebSocket server
    pub async fn start(&mut self, manager: Arc<CanvasManager>) -> Result<()> {
        if !self.config.enabled {
            info!("Canvas host is disabled, not starting server");
            return Ok(());
        }

        if self.server_handle.is_some() {
            warn!("Canvas host already started");
            return Ok(());
        }

        let bind_addr: SocketAddr = format!("{}:{}", self.config.bind, self.config.port)
            .parse()
            .map_err(|e| CanvasError::HostError(format!("Invalid bind address: {}", e)))?;

        let app = create_router(manager, self.config.clone());

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        self.shutdown_tx = Some(shutdown_tx);

        let handle = tokio::spawn(async move {
            let listener = match tokio::net::TcpListener::bind(bind_addr).await {
                Ok(l) => l,
                Err(e) => {
                    error!("Failed to bind canvas host: {}", e);
                    return;
                }
            };

            info!("Canvas host listening on {}", bind_addr);

            let server = axum::serve(listener, app);

            // Run server with shutdown signal
            let server = server.with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            });

            if let Err(e) = server.await {
                error!("Canvas server error: {}", e);
            }

            info!("Canvas host stopped");
        });

        self.server_handle = Some(handle);
        Ok(())
    }

    /// Stop the canvas server
    pub async fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }

        if let Some(handle) = self.server_handle.take() {
            let _ = handle.await;
        }
    }

    /// Check if the server is running
    pub fn is_running(&self) -> bool {
        self.server_handle.is_some()
    }

    /// Get the server configuration
    pub fn config(&self) -> &CanvasHostConfig {
        &self.config
    }
}

impl Drop for CanvasHost {
    fn drop(&mut self) {
        if self.server_handle.is_some() {
            // We can't await in drop, but we can trigger shutdown
            if let Some(tx) = self.shutdown_tx.take() {
                let _ = tx.send(());
            }
        }
    }
}

/// Application state for the canvas server
#[derive(Clone)]
struct CanvasAppState {
    manager: Arc<CanvasManager>,
    config: CanvasHostConfig,
}

/// Create the router for the canvas server
fn create_router(manager: Arc<CanvasManager>, config: CanvasHostConfig) -> Router {
    let state = CanvasAppState { manager, config };

    Router::new()
        // Health check
        .route("/health", get(health_handler))
        // Canvas CRUD
        .route("/api/canvas", post(create_canvas_handler))
        .route("/api/canvas/:canvas_id", get(get_canvas_handler))
        .route("/api/canvas/:canvas_id", post(update_canvas_handler))
        .route("/api/canvas/:canvas_id", delete(delete_canvas_handler))
        .route("/api/canvas/:canvas_id/components", post(push_components_handler))
        .route("/api/canvas/:canvas_id/reset", post(reset_canvas_handler))
        .route("/api/canvas/:canvas_id/patch", post(patch_component_handler))
        .route("/api/canvas/:canvas_id/snapshot", get(snapshot_handler))
        // WebSocket for real-time updates
        .route("/ws/canvas/:canvas_id", get(canvas_ws_handler))
        .route("/ws/canvas", get(canvas_ws_handler_no_id))
        // List canvases
        .route("/api/canvases", get(list_canvases_handler))
        // Static files (if configured)
        .fallback(static_file_handler)
        .with_state(state)
}

/// Health check handler
async fn health_handler() -> impl IntoResponse {
    Json(json!({
        "status": "healthy",
        "service": "canvas-host",
        "timestamp": now_ms()
    }))
}

/// Create a new canvas
async fn create_canvas_handler(
    State(state): State<CanvasAppState>,
    Json(request): Json<CreateCanvasRequest>,
) -> impl IntoResponse {
    // Validate auth token if configured
    if let Err(response) = check_auth(&state.config, &request.auth_token) {
        return response;
    }

    let canvas = state
        .manager
        .create(&request.session_key, request.title.as_deref());

    (StatusCode::CREATED, Json(json!({
        "success": true,
        "canvas": canvas
    })))
}

/// Get a canvas by ID
async fn get_canvas_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Query(params): Query<GetCanvasQuery>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response;
    }

    match state.manager.get(&canvas_id) {
        Ok(canvas) => (StatusCode::OK, Json(json!({
            "success": true,
            "canvas": canvas
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// Update canvas state
async fn update_canvas_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Json(request): Json<UpdateCanvasRequest>,
) -> impl IntoResponse {
    if let Err(response) = check_auth(&state.config, &request.auth_token) {
        return response;
    }

    match state.manager.update_state(&canvas_id, request.state) {
        Ok(()) => (StatusCode::OK, Json(json!({
            "success": true,
            "canvas_id": canvas_id
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// Delete a canvas
async fn delete_canvas_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Query(params): Query<DeleteCanvasQuery>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response;
    }

    match state.manager.delete(&canvas_id) {
        Ok(()) => (StatusCode::OK, Json(json!({
            "success": true
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// Push components to a canvas
async fn push_components_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Json(request): Json<PushComponentsRequest>,
) -> impl IntoResponse {
    if let Err(response) = check_auth(&state.config, &request.auth_token) {
        return response;
    }

    match state.manager.push(&canvas_id, request.components) {
        Ok(()) => (StatusCode::OK, Json(json!({
            "success": true,
            "canvas_id": canvas_id
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// Reset/clear a canvas
async fn reset_canvas_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Json(request): Json<AuthRequest>,
) -> impl IntoResponse {
    if let Err(response) = check_auth(&state.config, &request.auth_token) {
        return response;
    }

    match state.manager.reset(&canvas_id) {
        Ok(()) => (StatusCode::OK, Json(json!({
            "success": true,
            "canvas_id": canvas_id
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// Patch a component on a canvas
async fn patch_component_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Json(request): Json<PatchComponentRequest>,
) -> impl IntoResponse {
    if let Err(response) = check_auth(&state.config, &request.auth_token) {
        return response;
    }

    match state.manager.patch(&canvas_id, &request.component_id, request.patch) {
        Ok(()) => (StatusCode::OK, Json(json!({
            "success": true,
            "canvas_id": canvas_id,
            "component_id": request.component_id
        }))).into_response(),
        Err(e) => (
            match e {
                CanvasError::NotFound(_) => StatusCode::NOT_FOUND,
                _ => StatusCode::BAD_REQUEST,
            },
            Json(json!({
                "success": false,
                "error": e.to_string()
            }))
        ).into_response(),
    }
}

/// Get a snapshot of a canvas
async fn snapshot_handler(
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Query(params): Query<GetCanvasQuery>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response;
    }

    match state.manager.snapshot(&canvas_id) {
        Ok(snapshot) => (StatusCode::OK, Json(json!({
            "success": true,
            "snapshot": snapshot
        }))).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({
            "success": false,
            "error": e.to_string()
        }))).into_response(),
    }
}

/// List all canvases
async fn list_canvases_handler(
    State(state): State<CanvasAppState>,
    Query(params): Query<GetCanvasQuery>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response;
    }

    let canvases = state.manager.list_canvases();
    
    (StatusCode::OK, Json(json!({
        "success": true,
        "count": canvases.len(),
        "canvases": canvases
    }))).into_response()
}

/// WebSocket handler for canvas with specific ID
async fn canvas_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<CanvasAppState>,
    Path(canvas_id): Path<String>,
    Query(params): Query<WsQueryParams>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response.into_response();
    }

    ws.on_upgrade(move |socket| handle_canvas_socket(socket, state, Some(canvas_id)))
}

/// WebSocket handler for canvas without specific ID (creates/joins session canvas)
async fn canvas_ws_handler_no_id(
    ws: WebSocketUpgrade,
    State(state): State<CanvasAppState>,
    Query(params): Query<WsQueryParams>,
) -> impl IntoResponse {
    if let Err(response) = check_auth_query(&state.config, params.token.as_deref()) {
        return response.into_response();
    }

    // If session_key is provided, get or create canvas for that session
    let canvas_id = if let Some(session_key) = params.session_key {
        let canvas = state.manager.get_or_create(&session_key).map_err(|e| {
            let _ = socket
                .send(WsMessage::Text(
                    json!({ "error": format!("Failed to create canvas: {}", e) }).to_string(),
                ))
                .await;
        })?;
        Some(canvas.id)
    } else {
        None
    };

    ws.on_upgrade(move |socket| handle_canvas_socket(socket, state, canvas_id))
}

/// Handle a WebSocket connection for canvas
async fn handle_canvas_socket(
    mut socket: WebSocket,
    state: CanvasAppState,
    canvas_id: Option<String>,
) {
    let canvas_id = match canvas_id {
        Some(id) => id,
        None => {
            // Send error and close
            let _ = socket
                .send(WsMessage::Text(
                    json!({ "error": "No canvas ID provided" }).to_string(),
                ))
                .await;
            return;
        }
    };

    // Check if canvas exists
    if !state.manager.exists(&canvas_id) {
        let _ = socket
            .send(WsMessage::Text(
                json!({ "error": "Canvas not found" }).to_string(),
            ))
            .await;
        return;
    }

    // Create channel for receiving events
    let (tx, mut rx) = mpsc::unbounded_channel::<CanvasEvent>();

    // Subscribe to canvas events
    if let Err(e) = state.manager.subscribe(&canvas_id, tx.clone()) {
        let _ = socket
            .send(WsMessage::Text(
                json!({ "error": e.to_string() }).to_string(),
            ))
            .await;
        return;
    }

    // Send initial canvas state
    if let Ok(canvas) = state.manager.get(&canvas_id) {
        let init_msg = json!({
            "type": "init",
            "canvas": canvas
        });
        if socket.send(WsMessage::Text(init_msg.to_string())).await.is_err() {
            return;
        }
    }

    debug!(canvas_id = %canvas_id, "WebSocket connected");

    // Handle messages from both the socket and the event channel
    loop {
        tokio::select! {
            // Receive from WebSocket
            Some(msg) = socket.recv() => {
                match msg {
                    Ok(WsMessage::Text(text)) => {
                        trace!("Received WebSocket message: {}", text);
                        
                        // Parse as client message
                        match serde_json::from_str::<ClientMessage>(&text) {
                            Ok(client_msg) => {
                                handle_client_message(&state, &canvas_id, client_msg).await;
                            }
                            Err(e) => {
                                trace!("Failed to parse message: {}", e);
                            }
                        }
                    }
                    Ok(WsMessage::Close(_)) => {
                        debug!(canvas_id = %canvas_id, "WebSocket closed by client");
                        break;
                    }
                    Err(e) => {
                        warn!("WebSocket error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
            
            // Receive from event channel
            Some(event) = rx.recv() => {
                let msg = json!({
                    "type": "event",
                    "event": event
                });
                
                if socket.send(WsMessage::Text(msg.to_string())).await.is_err() {
                    break;
                }
            }
            
            // Channel closed
            else => {
                break;
            }
        }
    }

    debug!(canvas_id = %canvas_id, "WebSocket disconnected");
}

/// Handle a message from the client
async fn handle_client_message(state: &CanvasAppState, canvas_id: &str, msg: ClientMessage) {
    match msg {
        ClientMessage::Interaction { component_id, interaction_type, data } => {
            if let Err(e) = state.manager.handle_interaction(
                canvas_id,
                &component_id,
                &interaction_type,
                data.unwrap_or_default(),
            ) {
                trace!("Failed to handle interaction: {}", e);
            }
        }
        ClientMessage::Ping => {
            // Pong will be sent by the socket handler
        }
        ClientMessage::Subscribe { .. } => {
            // Already subscribed, ignore
        }
    }
}

/// Static file handler (serves the canvas UI)
async fn static_file_handler() -> impl IntoResponse {
    // Return a simple HTML page for now
    // In production, this would serve the built React/Vue/Svelte app
    (
        StatusCode::OK,
        [("Content-Type", "text/html")],
        CANVAS_UI_HTML,
    )
}

/// Simple HTML UI for the canvas (placeholder)
const CANVAS_UI_HTML: &str = r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Tinyrobot Canvas</title>
    <style>
        * { margin: 0; padding: 0; box-sizing: border-box; }
        body {
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
            background: #0f0f0f;
            color: #e0e0e0;
            min-height: 100vh;
        }
        .canvas-container {
            max-width: 1200px;
            margin: 0 auto;
            padding: 2rem;
        }
        .canvas-header {
            border-bottom: 1px solid #333;
            padding-bottom: 1rem;
            margin-bottom: 2rem;
        }
        .canvas-header h1 {
            font-size: 1.5rem;
            font-weight: 600;
        }
        .status-badge {
            display: inline-block;
            padding: 0.25rem 0.75rem;
            border-radius: 9999px;
            font-size: 0.75rem;
            font-weight: 500;
            margin-left: 0.5rem;
        }
        .status-connected {
            background: #065f46;
            color: #6ee7b7;
        }
        .status-disconnected {
            background: #7f1d1d;
            color: #fca5a5;
        }
        .components {
            display: flex;
            flex-direction: column;
            gap: 1rem;
        }
        .placeholder {
            text-align: center;
            padding: 4rem;
            color: #666;
            border: 2px dashed #333;
            border-radius: 0.5rem;
        }
    </style>
</head>
<body>
    <div class="canvas-container">
        <div class="canvas-header">
            <h1>
                🎨 Tinyrobot Canvas
                <span id="status" class="status-badge status-disconnected">Disconnected</span>
            </h1>
            <p style="color: #888; margin-top: 0.5rem;">Real-time agent-driven visual workspace</p>
        </div>
        <div id="components" class="components">
            <div class="placeholder">
                <p>Connect via WebSocket to see components</p>
                <p style="font-size: 0.875rem; margin-top: 0.5rem;">
                    ws://localhost:8081/ws/canvas/:canvas_id
                </p>
            </div>
        </div>
    </div>
    <script>
        // Simple WebSocket client
        const ws = new WebSocket('ws://' + window.location.host + '/ws/canvas');
        const statusEl = document.getElementById('status');
        const componentsEl = document.getElementById('components');
        
        ws.onopen = () => {
            statusEl.textContent = 'Connected';
            statusEl.className = 'status-badge status-connected';
        };
        
        ws.onclose = () => {
            statusEl.textContent = 'Disconnected';
            statusEl.className = 'status-badge status-disconnected';
        };
        
        ws.onmessage = (event) => {
            const data = JSON.parse(event.data);
            console.log('Received:', data);
            
            if (data.type === 'init') {
                renderCanvas(data.canvas);
            } else if (data.type === 'event') {
                handleEvent(data.event);
            }
        };
        
        function renderCanvas(canvas) {
            if (!canvas.components || canvas.components.length === 0) {
                return;
            }
            
            componentsEl.innerHTML = canvas.components.map(comp => {
                switch(comp.type) {
                    case 'text':
                        return `<div style="padding: 1rem; background: #1a1a1a; border-radius: 0.5rem;">${escapeHtml(comp.content)}</div>`;
                    case 'progress':
                        const pct = (comp.value / comp.max * 100).toFixed(1);
                        return `
                            <div style="padding: 1rem; background: #1a1a1a; border-radius: 0.5rem;">
                                <div style="background: #333; height: 0.5rem; border-radius: 0.25rem; overflow: hidden;">
                                    <div style="background: #3b82f6; width: ${pct}%; height: 100%; transition: width 0.3s;"></div>
                                </div>
                                <p style="margin-top: 0.5rem; font-size: 0.875rem; color: #888;">${pct}%</p>
                            </div>
                        `;
                    case 'status':
                        const colors = {
                            info: '#3b82f6',
                            success: '#10b981',
                            warning: '#f59e0b',
                            error: '#ef4444',
                            loading: '#8b5cf6'
                        };
                        return `<div style="padding: 1rem; background: #1a1a1a; border-radius: 0.5rem; border-left: 4px solid ${colors[comp.status] || '#888'};">${escapeHtml(comp.message)}</div>`;
                    default:
                        return `<div style="padding: 1rem; background: #1a1a1a; border-radius: 0.5rem; color: #888;">Component: ${comp.type}</div>`;
                }
            }).join('');
        }
        
        function handleEvent(event) {
            // Handle real-time updates
            console.log('Event:', event);
        }
        
        function escapeHtml(text) {
            const div = document.createElement('div');
            div.textContent = text;
            return div.innerHTML;
        }
    </script>
</body>
</html>"#;

/// Check auth token from request body
fn check_auth(config: &CanvasHostConfig, token: &Option<String>) -> std::result::Result<(), axum::response::Response> {
    if let Some(expected) = &config.auth_token {
        match token {
            Some(provided) if provided == expected => Ok(()),
            _ => Err((
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid or missing auth token" }))
            ).into_response()),
        }
    } else {
        Ok(())
    }
}

/// Check auth token from query params
fn check_auth_query(config: &CanvasHostConfig, token: Option<&str>) -> std::result::Result<(), axum::response::Response> {
    if let Some(expected) = &config.auth_token {
        match token {
            Some(provided) if provided == expected => Ok(()),
            _ => Err((
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Invalid or missing auth token" }))
            ).into_response()),
        }
    } else {
        Ok(())
    }
}

/// Get current timestamp in milliseconds
fn now_ms() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

// Request/Response types

#[derive(Debug, Deserialize)]
struct CreateCanvasRequest {
    session_key: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GetCanvasQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DeleteCanvasQuery {
    #[serde(default)]
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateCanvasRequest {
    #[serde(default)]
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PushComponentsRequest {
    components: Vec<Component>,
    #[serde(default)]
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AuthRequest {
    #[serde(default)]
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PatchComponentRequest {
    component_id: String,
    patch: ComponentPatch,
    #[serde(default)]
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct WsQueryParams {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    session_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Interaction {
        component_id: String,
        interaction_type: String,
        #[serde(default)]
        data: Option<serde_json::Value>,
    },
    Ping,
    Subscribe {
        canvas_id: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canvas_host_creation() {
        let config = CanvasHostConfig::default();
        let host = CanvasHost::new(config);
        assert!(!host.is_running());
    }

    #[test]
    fn test_create_router() {
        let manager = Arc::new(CanvasManager::default());
        let config = CanvasHostConfig::default();
        let _router = create_router(manager, config);
    }
}
