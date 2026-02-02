//! MCP Client Implementation
//!
//! Model Context Protocol client for connecting to MCP servers.
//! Supports connections via stdio and WebSocket.
//!
//! # Example
//!
//! ```ignore
//! use tinyrobot::mcp::McpClient;
//!
//! // Connect via stdio to an MCP server
//! let client = McpClient::connect_stdio(&config).await?;
//!
//! // List available tools
//! let tools = client.list_tools().await?;
//!
//! // Call a tool
//! let result = client.call_tool("echo", json!({"message": "Hello"})).await?;
//! ```

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, error, info, span, warn, Level};

pub mod client;
pub mod types;

pub use client::{Connection, McpClient, StdioConnection, WebSocketConnection};
pub use types::{
    CallToolRequest, CallToolResponse, ClientCapabilities, Content, GetPromptRequest,
    GetPromptResponse, ImplementationInfo, InitializeRequest, InitializeResponse, JsonRpcMessage,
    ListPromptsResponse, ListResourcesResponse, ListToolsResponse, McpConfig, McpError, McpPrompt,
    McpResource, McpServerConfig, McpTool, Notification, PromptMessage, ReadResourceRequest,
    ReadResourceResponse, RequestId, ResourceContent, Result, ServerCapabilities,
};

/// MCP protocol version
pub const MCP_VERSION: &str = "2024-11-05";

/// Client name for MCP handshake
const CLIENT_NAME: &str = "tinyrobot";

/// Client version from Cargo.toml
const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");
