//! MCP WebSocket Handler
//!
//! Provides WebSocket endpoint for bidirectional MCP communication:
//! - WS /mcp - Full-duplex MCP protocol over WebSocket
//! - Supports all MCP methods: initialize, tools/list, tools/call, etc.
//! - Automatic JSON-RPC 2.0 message framing

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::{stream::SplitStream, SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, info, warn};

use super::mcp::{McpServer, Request, RequestId, Response as McpResponse, SERVER_VERSION};

/// WebSocket connection state for MCP
#[derive(Clone)]
pub struct McpWsState {
    /// MCP server instance (shared across connections)
    pub mcp_server: Arc<Mutex<McpServer>>,
    /// Connection counter
    pub connection_count: Arc<std::sync::atomic::AtomicUsize>,
}

impl McpWsState {
    /// Create new WebSocket state
    pub fn new(mcp_server: McpServer) -> Self {
        Self {
            mcp_server: Arc::new(Mutex::new(mcp_server)),
            connection_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    /// Increment connection count
    pub fn increment_connections(&self) {
        self.connection_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Decrement connection count
    pub fn decrement_connections(&self) {
        self.connection_count
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// Get current connection count
    pub fn connection_count(&self) -> usize {
        self.connection_count
            .load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Handle WebSocket upgrade for MCP
pub async fn mcp_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<McpWsState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
) -> impl IntoResponse {
    info!("MCP WebSocket connection from {}", addr);

    state.increment_connections();

    ws.on_upgrade(move |socket| handle_mcp_websocket(socket, state, addr))
}

/// Handle the WebSocket connection
async fn handle_mcp_websocket(socket: WebSocket, state: McpWsState, addr: SocketAddr) {
    let (mut sender, receiver) = socket.split();

    // Create channel for sending messages to this connection
    let (tx, mut rx) = mpsc::channel::<String>(100);

    // Spawn a task to forward messages from the channel to the WebSocket
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Err(e) = sender.send(Message::Text(msg)).await {
                warn!("Failed to send WebSocket message: {}", e);
                break;
            }
        }
    });

    // Process incoming messages - use tx channel for sending to avoid sender ownership issues
    let receive_task = tokio::spawn(handle_ws_messages(
        receiver,
        state.clone(),
        addr,
        tx.clone(),
    ));

    // Wait for either task to complete
    tokio::select! {
        _ = send_task => {
            info!("MCP WebSocket send task completed for {}", addr);
        }
        _ = receive_task => {
            info!("MCP WebSocket receive task completed for {}", addr);
        }
    }

    state.decrement_connections();
    info!("MCP WebSocket disconnected: {}", addr);
}

/// Handle incoming WebSocket messages
async fn handle_ws_messages(
    mut receiver: SplitStream<WebSocket>,
    state: McpWsState,
    addr: SocketAddr,
    tx: mpsc::Sender<String>,
) {
    let mut server = state.mcp_server.lock().await;

    while let Some(result) = receiver.next().await {
        match result {
            Ok(Message::Text(text)) => {
                debug!("MCP WS received from {}: {}", addr, text);

                // Parse the JSON-RPC request
                match serde_json::from_str::<Request>(&text) {
                    Ok(request) => {
                        // Handle the request
                        let response = server.handle_request(request).await;

                        // Send the response
                        let response_json = response.to_json_value().to_string();
                        if let Err(e) = tx.send(response_json).await {
                            warn!("Failed to send response: {}", e);
                            break;
                        }
                    }
                    Err(e) => {
                        // Parse error
                        let error_response = serde_json::json!({
                            "jsonrpc": "2.0",
                            "id": null,
                            "error": {
                                "code": -32700,
                                "message": "Parse error",
                                "data": format!("Invalid JSON: {}", e)
                            }
                        });
                        if let Err(e) = tx.send(error_response.to_string()).await {
                            warn!("Failed to send error: {}", e);
                            break;
                        }
                    }
                }
            }
            Ok(Message::Binary(data)) => {
                debug!("MCP WS binary message from {}: {} bytes", addr, data.len());

                // Try to parse as text first (clone data to avoid ownership issues)
                if let Ok(text) = String::from_utf8(data.clone()) {
                    if let Ok(request) = serde_json::from_str::<Request>(&text) {
                        let response = server.handle_request(request).await;
                        let response_json = response.to_json_value().to_string();
                        if let Err(e) = tx.send(response_json).await {
                            warn!("Failed to send response: {}", e);
                            break;
                        }
                    }
                } else {
                    // Binary data - try JSON parse
                    if let Ok(request) = serde_json::from_slice::<Request>(&data) {
                        let response = server.handle_request(request).await;
                        if let Ok(json) = serde_json::to_string(&response) {
                            if let Err(e) = tx.send(json).await {
                                warn!("Failed to send response: {}", e);
                                break;
                            }
                        }
                    }
                }
            }
            Ok(Message::Ping(data)) => {
                // Forward ping to the send task via tx channel for pong response
                if let Err(e) = tx
                    .send(format!("PING:{}", String::from_utf8_lossy(&data)))
                    .await
                {
                    warn!("Failed to forward ping: {}", e);
                    break;
                }
            }
            Ok(Message::Pong(_)) => {
                // Pong received, connection is alive
            }
            Ok(Message::Close(_)) => {
                info!("MCP WS close received from {}", addr);
                break;
            }
            Err(e) => {
                warn!("MCP WS error from {}: {}", addr, e);
                break;
            }
        }
    }
}

/// Create the WebSocket router for MCP
pub fn create_mcp_ws_router(state: McpWsState) -> Router {
    Router::new()
        .route("/mcpws", get(mcp_ws_handler))
        .with_state(state)
}

/// Add MCP WebSocket route to existing router
pub fn add_mcp_ws_route(router: Router<McpWsState>, _state: McpWsState) -> Router<McpWsState> {
    router.route("/mcpws", get(mcp_ws_handler))
}

/// Get the SSE message format for MCP
#[derive(Debug, Serialize, Deserialize)]
pub struct McpSseEvent {
    /// Event type
    #[serde(rename = "type")]
    pub event_type: String,
    /// Event data
    pub data: Value,
    /// Request ID (for responses)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<RequestId>,
}

impl McpSseEvent {
    /// Create a new SSE event
    pub fn new(event_type: impl Into<String>, data: Value) -> Self {
        Self {
            event_type: event_type.into(),
            data,
            id: None,
        }
    }

    /// Create a response event
    pub fn response(id: RequestId, result: Value) -> Self {
        Self {
            event_type: "response".to_string(),
            data: json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            }),
            id: Some(id),
        }
    }

    /// Create an error event
    pub fn error(id: Option<RequestId>, code: i32, message: String) -> Self {
        Self {
            event_type: "error".to_string(),
            data: json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {
                    "code": code,
                    "message": message
                }
            }),
            id,
        }
    }

    /// Serialize to SSE format
    pub fn to_sse(&self) -> String {
        format!(
            "event: {}\ndata: {}\n\n",
            self.event_type,
            serde_json::to_string(&self.data).unwrap_or_default()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_sse_event_format() {
        let event = McpSseEvent::response(RequestId::Number(1), json!({"status": "ok"}));
        let sse = event.to_sse();
        assert!(sse.contains("event: response\n"));
        assert!(sse.contains("data: "));
        assert!(sse.contains("\n\n"));
    }

    #[tokio::test]
    async fn test_ws_state_connection_count() {
        let server = McpServer::new();
        let state = McpWsState::new(server);

        assert_eq!(state.connection_count(), 0);

        state.increment_connections();
        assert_eq!(state.connection_count(), 1);

        state.increment_connections();
        assert_eq!(state.connection_count(), 2);

        state.decrement_connections();
        assert_eq!(state.connection_count(), 1);
    }
}
