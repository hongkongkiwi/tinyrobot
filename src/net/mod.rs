//! Network utilities
//!
//! Provides networking functionality including:
//! - Streaming responses (SSE, chunked)
//! - MCP protocol implementation
//! - Webhook connectors
//! - MCP HTTP/WebSocket endpoints

pub mod mcp;
pub mod mcp_http;
pub mod mcp_ws;
pub mod streaming;
pub mod webhook;

pub use mcp::{
    server_info, Content, ErrorResponse, McpServer, Prompt, Request, RequestId, Resource, Response,
    Tool, ToolOutput,
};
pub use mcp_http::{create_mcp_router, McpHttpConfig, McpHttpState};
pub use mcp_ws::{add_mcp_ws_route, create_mcp_ws_router, McpSseEvent, McpWsState};
pub use streaming::{
    ChunkBuilder, StreamConfig, StreamItem, StreamMetrics, StreamReceiver, StreamSender,
};
pub use webhook::{
    verify_webhook_signature, DeliveryResult, DeliveryStatus, IncomingWebhookRequest,
    RegisteredWebhook, SignatureFormat, WebhookConfig, WebhookError, WebhookPayload,
    WebhookRegistry, WebhookSender, WebhookTracker,
};
