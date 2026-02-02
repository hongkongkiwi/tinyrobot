//! MCP HTTP Endpoint Handler
//!
//! Provides HTTP endpoints for MCP protocol communication:
//! - POST /mcp - Main MCP message endpoint (JSON-RPC 2.0)
//! - GET /mcp - SSE endpoint for server-to-client notifications
//! - GET /mcp/tools - List available MCP tools
//! - GET /mcp/health - Health check for MCP server

use axum::{
    body::Bytes,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use tracing::debug;

use super::mcp::{McpServer, Request, RequestId, Response as McpResponse, SERVER_VERSION};

/// MCP HTTP configuration
#[derive(Debug, Clone)]
pub struct McpHttpConfig {
    /// Enable MCP HTTP endpoints
    pub enabled: bool,
    /// Base path for MCP endpoints
    pub base_path: String,
    /// CORS origins (empty = all origins)
    pub cors_origins: Vec<String>,
}

impl Default for McpHttpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            base_path: "/mcp".to_string(),
            cors_origins: Vec::new(),
        }
    }
}

/// MCP HTTP state
#[derive(Clone)]
pub struct McpHttpState {
    /// MCP server instance
    pub mcp_server: Arc<tokio::sync::Mutex<McpServer>>,
    /// Configuration
    pub config: McpHttpConfig,
}

impl McpHttpState {
    /// Create new MCP HTTP state
    pub fn new(mcp_server: McpServer) -> Self {
        Self {
            mcp_server: Arc::new(tokio::sync::Mutex::new(mcp_server)),
            config: McpHttpConfig::default(),
        }
    }
}

/// Create the MCP HTTP router
pub fn create_mcp_router(state: McpHttpState) -> Router {
    let base = state.config.base_path.clone();

    Router::new()
        .route(&format!("{}/health", base), get(mcp_health_handler))
        .route(&format!("{}/tools", base), get(mcp_list_tools_handler))
        .route(&base, post(mcp_message_handler))
        .with_state(state)
}

/// GET /mcp/health - Health check for MCP server
async fn mcp_health_handler(State(state): State<McpHttpState>) -> Json<Value> {
    let _server = state.mcp_server.lock().await;
    Json(json!({
        "status": "ok",
        "version": SERVER_VERSION,
        "protocolVersion": super::mcp::MCP_VERSION,
    }))
}

/// GET /mcp/tools - List available MCP tools
async fn mcp_list_tools_handler(State(state): State<McpHttpState>) -> Json<Value> {
    let server = state.mcp_server.lock().await;
    let tools: Vec<Value> = server
        .tools()
        .values()
        .map(|t| serde_json::to_value(t).unwrap_or_else(|_| json!({})))
        .collect();

    Json(json!({
        "tools": tools,
        "count": tools.len(),
    }))
}

/// POST /mcp - Main MCP message endpoint
async fn mcp_message_handler(
    State(state): State<McpHttpState>,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    // Parse the JSON-RPC 2.0 request
    let request: Result<Request, _> = serde_json::from_slice(&body);

    let mut server = state.mcp_server.lock().await;

    match request {
        Ok(req) => {
            debug!("MCP request: method={}, id={:?}", req.method, req.id);

            // Handle the request
            let response = server.handle_request(req).await;

            // Return the response
            (StatusCode::OK, Json(response.to_json_value()))
        }
        Err(e) => {
            debug!("MCP parse error: {}", e);

            // Return a parse error response
            let error_response = serde_json::json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {
                    "code": -32700,
                    "message": "Parse error",
                    "data": format!("Invalid JSON: {}", e)
                }
            });

            (StatusCode::BAD_REQUEST, Json(error_response))
        }
    }
}

/// Parse request ID from JSON
fn parse_request_id(value: &Value) -> RequestId {
    match value {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                RequestId::Number(i)
            } else {
                RequestId::String(value.to_string())
            }
        }
        Value::String(s) => RequestId::String(s.clone()),
        _ => RequestId::String(value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
        routing::get,
        Router,
    };
    use futures_util::StreamExt;
    use tower::ServiceExt;

    fn test_state() -> McpHttpState {
        let server = McpServer::new();
        McpHttpState::new(server)
    }

    /// Helper to collect body bytes from a Body stream
    async fn collect_body_bytes(body: Body) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(chunk) => bytes.extend_from_slice(&chunk),
                Err(_) => break,
            }
        }
        bytes
    }

    #[tokio::test]
    async fn test_mcp_health() {
        let state = test_state();
        let router = create_mcp_router(state);

        let req = Request::builder()
            .method("GET")
            .uri("/mcp/health")
            .body(Body::empty())
            .unwrap();

        let response = router.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = collect_body_bytes(response.into_body()).await;
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["status"], "ok");
    }

    #[tokio::test]
    async fn test_mcp_list_tools() {
        let state = test_state();
        let router = create_mcp_router(state);

        let req = Request::builder()
            .method("GET")
            .uri("/mcp/tools")
            .body(Body::empty())
            .unwrap();

        let response = router.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = collect_body_bytes(response.into_body()).await;
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert!(json["tools"].is_array());
    }

    #[tokio::test]
    async fn test_mcp_initialize() {
        let state = test_state();
        let router = create_mcp_router(state);

        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "test-client",
                    "version": "1.0.0"
                }
            }
        });

        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&request).unwrap()))
            .unwrap();

        let response = router.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = collect_body_bytes(response.into_body()).await;
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], 1);
        assert!(json["result"].is_object());
    }

    #[tokio::test]
    async fn test_mcp_ping() {
        let state = test_state();
        let router = create_mcp_router(state);

        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "ping"
        });

        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_string(&request).unwrap()))
            .unwrap();

        let response = router.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = collect_body_bytes(response.into_body()).await;
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["jsonrpc"], "2.0");
        assert_eq!(json["id"], 2);
        assert_eq!(json["result"], json!({}));
    }

    #[tokio::test]
    async fn test_mcp_invalid_json() {
        let state = test_state();
        let router = create_mcp_router(state);

        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .body(Body::from("not valid json"))
            .unwrap();

        let response = router.oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let body = collect_body_bytes(response.into_body()).await;
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["error"]["code"], -32700);
    }
}
