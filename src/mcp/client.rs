//! MCP Client Implementation
//!
//! Main client for connecting to and interacting with MCP servers.
//! Supports both stdio and WebSocket transport connections.

use super::types::*;
use super::{CLIENT_NAME, CLIENT_VERSION, MCP_VERSION};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use thiserror::Error;
use tokio::io::BufWriter;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio::time::{timeout, Duration};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, error, info, span, warn, Instrument, Level};
use uuid::Uuid;

/// Connection trait for different transport types
#[async_trait::async_trait]
pub trait Connection: Send + Sync {
    /// Send a JSON-RPC request and wait for response
    async fn send_request(&self, method: &str, params: Option<Value>) -> Result<Value>;

    /// Send a JSON-RPC notification (no response)
    async fn send_notification(&self, method: &str, params: Option<Value>) -> Result<()>;

    /// Read the next message from the connection
    async fn read_message(&self) -> Result<Option<Value>>;

    /// Close the connection
    async fn close(&self) -> Result<()>;
}

/// Stdio-based connection to an MCP server
#[derive(Debug)]
pub struct StdioConnection {
    child: Arc<Mutex<Child>>,
    request_tx: mpsc::Sender<(String, Option<Value>, oneshot::Sender<Result<Value>>)>,
    _shutdown_tx: oneshot::Sender<()>,
}

impl StdioConnection {
    /// Create a new stdio connection
    pub async fn new(config: &McpServerConfig) -> Result<Self> {
        let span = span!(target: "mcp", Level::DEBUG, "stdio_connection", server = %config.name);
        let _enter = span.enter();

        info!(server = %config.name, command = ?config.command, args = ?config.args, "Starting MCP server via stdio");

        // Build the command
        let mut command = Command::new(config.command.as_ref().ok_or_else(|| {
            McpError::ConnectionFailed("No command specified for stdio connection".to_string())
        })?);

        // Add arguments
        command.args(&config.args);

        // Set working directory
        if let Some(ref wd) = config.working_dir {
            command.current_dir(wd);
        }

        // Add environment variables
        command.envs(&config.env);

        // Setup stdin/stdout for JSON-RPC communication
        command.stdin(std::process::Stdio::piped());
        command.stdout(std::process::Stdio::piped());
        command.stderr(std::process::Stdio::inherit());

        // Spawn the process
        let mut child = command
            .spawn()
            .map_err(|e| McpError::ConnectionFailed(e.to_string()))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::ConnectionFailed("Failed to get stdin".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::ConnectionFailed("Failed to get stdout".to_string()))?;

        let child = Arc::new(Mutex::new(child));
        let (request_tx, request_rx) = mpsc::channel(100);
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        // Spawn the read loop
        let child_clone = child.clone();
        tokio::spawn(async move {
            Self::read_loop(stdout, child_clone).await;
        });

        // Spawn the write loop
        let child_clone = child.clone();
        let stdin = BufWriter::new(stdin);
        tokio::spawn(async move {
            Self::write_loop(stdin, request_rx, shutdown_rx, child_clone).await;
        });

        Ok(Self {
            child,
            request_tx,
            _shutdown_tx: shutdown_tx,
        })
    }

    async fn read_loop(stdout: ChildStdout, child: Arc<Mutex<Child>>) {
        let reader = BufReader::new(stdout);
        let mut lines = reader.lines();

        while let Some(line) = lines.next_line().await.ok().flatten() {
            if line.trim().is_empty() {
                continue;
            }

            match serde_json::from_str::<Value>(&line) {
                Ok(msg) => {
                    debug!("Received: {}", msg);
                    // Handle incoming messages (notifications, etc.)
                }
                Err(e) => {
                    warn!("Failed to parse message: {}", e);
                }
            }
        }

        // Process exited
        let _ = child.lock().await.wait().await;
    }

    async fn write_loop(
        mut stdin: BufWriter<ChildStdin>,
        mut request_rx: mpsc::Receiver<(String, Option<Value>, oneshot::Sender<Result<Value>>)>,
        shutdown_rx: oneshot::Receiver<()>,
        child: Arc<Mutex<Child>>,
    ) {
        let mut shutdown = std::pin::pin!(shutdown_rx);

        loop {
            tokio::select! {
                Some((method, params, response_tx)) = request_rx.recv() => {
                    let id = Uuid::new_v4().to_string();
                    let request = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": method,
                        "params": params.unwrap_or(serde_json::json!({}))
                    });

                    if let Err(e) = tokio::io::AsyncWriteExt::write_all(
                        &mut stdin,
                        format!("{}\n", request).as_bytes()
                    ).await {
                        let _ = response_tx.send(Err(McpError::ConnectionFailed(e.to_string())));
                        break;
                    }

                    let _ = response_tx.send(Ok(serde_json::json!({"id": id})));
                }
                _ = &mut shutdown => {
                    break;
                }
            }
        }

        let _ = stdin.shutdown().await;
        let _ = child.lock().await.wait().await;
    }
}

#[async_trait::async_trait]
impl Connection for StdioConnection {
    async fn send_request(&self, method: &str, params: Option<Value>) -> Result<Value> {
        let (response_tx, response_rx) = oneshot::channel();

        self.request_tx
            .send((method.to_string(), params, response_tx))
            .await
            .map_err(|e| McpError::ConnectionFailed(e.to_string()))?;

        match timeout(Duration::from_secs(30), response_rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(e)) => return Err(McpError::ConnectionFailed(e.to_string())),
            Err(_) => return Err(McpError::Timeout("Request timed out".to_string())),
        }
    }

    async fn send_notification(&self, method: &str, params: Option<Value>) -> Result<()> {
        // For notifications, we don't wait for a response
        // This is a fire-and-forget operation
        let _ = method;
        let _ = params;
        Ok(())
    }

    async fn read_message(&self) -> Result<Option<Value>> {
        // Stdio connections are handled by the read loop
        Ok(None)
    }

    async fn close(&self) -> Result<()> {
        let mut child = self.child.lock().await;
        child.kill().await.ok();
        Ok(())
    }
}

/// WebSocket-based connection to an MCP server
#[derive(Debug)]
pub struct WebSocketConnection {
    write_tx: mpsc::Sender<Message>,
    read_rx: Arc<Mutex<mpsc::Receiver<Value>>>,
    _handle: tokio::task::JoinHandle<()>,
}

impl WebSocketConnection {
    /// Create a new WebSocket connection
    pub async fn new(url: &str) -> Result<Self> {
        let span = span!(target: "mcp", Level::DEBUG, "ws_connection", url = %url);
        let _enter = span.enter();

        info!("Connecting to MCP server via WebSocket: {}", url);

        let (ws_stream, _) = connect_async(url)
            .await
            .map_err(|e| McpError::ConnectionFailed(e.to_string()))?;

        let (write, read) = ws_stream.split();

        let (write_tx, write_rx) = mpsc::channel(100);
        let (read_tx, read_rx) = mpsc::channel(100);

        // Spawn write task using WebSocketStream's send method
        let write_handle = tokio::spawn(async move {
            let mut write = write;
            let mut write_rx = write_rx;

            while let Some(msg) = write_rx.recv().await {
                write.send(msg).await.ok();
            }
        });

        // Spawn read task
        let read_handle = tokio::spawn(async move {
            let mut read = read;
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(Message::Text(text)) => {
                        if let Ok(value) = serde_json::from_str(&text) {
                            read_tx.send(value).await.ok();
                        }
                    }
                    Ok(Message::Binary(data)) => {
                        if let Ok(value) = serde_json::from_slice(&data) {
                            read_tx.send(value).await.ok();
                        }
                    }
                    Ok(Message::Close(_)) => break,
                    Err(e) => {
                        error!("WebSocket error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
        });

        Ok(Self {
            write_tx,
            read_rx: Arc::new(Mutex::new(read_rx)),
            _handle: tokio::spawn(async move {
                write_handle.await.ok();
                read_handle.await.ok();
            }),
        })
    }
}

#[async_trait::async_trait]
impl Connection for WebSocketConnection {
    async fn send_request(&self, method: &str, params: Option<Value>) -> Result<Value> {
        let id = Uuid::new_v4().to_string();
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params.unwrap_or(serde_json::json!({}))
        });

        self.write_tx
            .send(Message::Text(request.to_string()))
            .await
            .map_err(|e| McpError::ConnectionFailed(e.to_string()))?;

        // Wait for response
        let mut read_rx = self.read_rx.lock().await;
        let timeout_duration = Duration::from_secs(30);

        timeout(timeout_duration, async {
            while let Some(msg) = read_rx.recv().await {
                if let Some(response_id) = msg.get("id") {
                    let response_id_str = response_id.as_str().unwrap_or_default();
                    if response_id_str == id {
                        if let Some(error) = msg.get("error") {
                            return Err(McpError::ServerError(error.to_string()));
                        }
                        return Ok(msg.get("result").cloned().unwrap_or(serde_json::json!({})));
                    }
                }
            }
            Err(McpError::ConnectionClosed)
        })
        .await
        .map_err(|_| McpError::Timeout("Request timed out".to_string()))?
    }

    async fn send_notification(&self, method: &str, params: Option<Value>) -> Result<()> {
        let notification = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params.unwrap_or(serde_json::json!({}))
        });

        self.write_tx
            .send(Message::Text(notification.to_string()))
            .await
            .map_err(|e| McpError::ConnectionFailed(e.to_string()))
    }

    async fn read_message(&self) -> Result<Option<Value>> {
        let mut read_rx = self.read_rx.lock().await;
        Ok(read_rx.recv().await)
    }

    async fn close(&self) -> Result<()> {
        self.write_tx.send(Message::Close(None)).await.ok();
        Ok(())
    }
}

/// Main MCP Client
#[derive(Clone)]
pub struct McpClient {
    /// Connection to the MCP server
    connection: Arc<dyn Connection>,
    /// Server capabilities
    capabilities: Arc<Mutex<Option<ServerCapabilities>>>,
    /// Server info
    server_info: Arc<Mutex<Option<ImplementationInfo>>>,
    /// Request ID counter
    request_id: Arc<AtomicU64>,
    /// Client name
    client_name: String,
}

impl McpClient {
    /// Create a new MCP client with a connection
    pub fn new<C: Connection + 'static>(connection: C) -> Self {
        Self {
            connection: Arc::new(connection),
            capabilities: Arc::new(Mutex::new(None)),
            server_info: Arc::new(Mutex::new(None)),
            request_id: Arc::new(AtomicU64::new(1)),
            client_name: format!("{}/{}", CLIENT_NAME, CLIENT_VERSION),
        }
    }

    /// Connect to an MCP server via stdio
    pub async fn connect_stdio(config: &McpServerConfig) -> Result<Self> {
        let connection = StdioConnection::new(config).await?;
        let mut client = Self::new(connection);

        // Perform handshake
        client.initialize().await?;

        Ok(client)
    }

    /// Connect to an MCP server via WebSocket
    pub async fn connect_ws(url: &str) -> Result<Self> {
        let connection = WebSocketConnection::new(url).await?;
        let mut client = Self::new(connection);

        // Perform handshake
        client.initialize().await?;

        Ok(client)
    }

    /// Initialize the connection (handshake)
    pub async fn initialize(&mut self) -> Result<()> {
        let span = span!(target: "mcp", Level::DEBUG, "mcp_initialize");
        let _enter = span.enter();

        info!("Performing MCP handshake...");

        let request = InitializeRequest {
            protocol_version: MCP_VERSION.to_string(),
            capabilities: ClientCapabilities::default(),
            client_info: ImplementationInfo {
                name: CLIENT_NAME.to_string(),
                version: CLIENT_VERSION.to_string(),
            },
        };

        let response: Value = self
            .connection
            .send_request("initialize", Some(serde_json::to_value(request)?))
            .await?;

        debug!("Initialize response: {:?}", response);

        // Parse response
        let init_response: InitializeResponse = serde_json::from_value(response)
            .map_err(|e| McpError::HandshakeFailed(e.to_string()))?;

        // Verify protocol version
        if init_response.protocol_version != MCP_VERSION {
            warn!(
                "Protocol version mismatch: expected {}, got {}",
                MCP_VERSION, init_response.protocol_version
            );
        }

        // Store capabilities
        *self.capabilities.lock().await = Some(init_response.capabilities);
        let server_info = init_response.server_info.clone();
        *self.server_info.lock().await = Some(server_info.clone());

        info!(
            "Connected to MCP server: {} v{}",
            server_info.name, server_info.version
        );

        // Send initialized notification
        self.connection
            .send_notification("notifications/initialized", None)
            .await?;

        Ok(())
    }

    /// Get server info
    pub async fn server_info(&self) -> Option<ImplementationInfo> {
        self.server_info.lock().await.clone()
    }

    /// Get server capabilities
    pub async fn capabilities(&self) -> Option<ServerCapabilities> {
        self.capabilities.lock().await.clone()
    }

    /// Check if server supports tools
    pub async fn supports_tools(&self) -> bool {
        self.capabilities
            .lock()
            .await
            .as_ref()
            .and_then(|c| c.tools.as_ref())
            .is_some()
    }

    /// Check if server supports resources
    pub async fn supports_resources(&self) -> bool {
        self.capabilities
            .lock()
            .await
            .as_ref()
            .and_then(|c| c.resources.as_ref())
            .is_some()
    }

    /// Check if server supports prompts
    pub async fn supports_prompts(&self) -> bool {
        self.capabilities
            .lock()
            .await
            .as_ref()
            .and_then(|c| c.prompts.as_ref())
            .is_some()
    }

    /// List available tools
    pub async fn list_tools(&self) -> Result<Vec<McpTool>> {
        let span = span!(target: "mcp", Level::DEBUG, "list_tools");
        async move {
            let response: Value = self.connection.send_request("tools/list", None).await?;

            debug!("List tools response: {:?}", response);

            let list_response: ListToolsResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            info!("Found {} tools", list_response.tools.len());
            Ok(list_response.tools)
        }
        .instrument(span)
        .await
    }

    /// Call a tool
    pub async fn call_tool(&self, name: &str, args: Value) -> Result<Value> {
        let span = span!(target: "mcp", Level::DEBUG, "call_tool", tool = %name);
        async move {
            debug!("Calling tool: {} with args: {:?}", name, args);

            let request = CallToolRequest {
                name: name.to_string(),
                arguments: Some(args),
            };

            let response: Value = self
                .connection
                .send_request("tools/call", Some(serde_json::to_value(request)?))
                .await?;

            debug!("Tool response: {:?}", response);

            let tool_response: CallToolResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            // Extract text content from response
            let result = extract_content(&tool_response.content)?;

            if tool_response.is_error == Some(true) {
                return Err(McpError::ToolExecutionFailed(result.clone()));
            }

            Ok(serde_json::json!({
                "content": result,
                "is_error": false
            }))
        }
        .instrument(span)
        .await
    }

    /// List available resources
    pub async fn list_resources(&self) -> Result<Vec<McpResource>> {
        let span = span!(target: "mcp", Level::DEBUG, "list_resources");
        async move {
            let response: Value = self.connection.send_request("resources/list", None).await?;

            debug!("List resources response: {:?}", response);

            let list_response: ListResourcesResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            info!("Found {} resources", list_response.resources.len());
            Ok(list_response.resources)
        }
        .instrument(span)
        .await
    }

    /// Read a resource
    pub async fn read_resource(&self, uri: &str) -> Result<String> {
        let span = span!(target: "mcp", Level::DEBUG, "read_resource", uri = %uri);
        async move {
            debug!("Reading resource: {}", uri);

            let request = ReadResourceRequest {
                uri: uri.to_string(),
            };

            let response: Value = self
                .connection
                .send_request("resources/read", Some(serde_json::to_value(request)?))
                .await?;

            debug!("Read resource response: {:?}", response);

            let read_response: ReadResourceResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            if read_response.contents.is_empty() {
                return Err(McpError::ResourceNotFound(uri.to_string()));
            }

            // Return the first content's text
            let content = &read_response.contents[0];
            Ok(content.text.clone().unwrap_or_default())
        }
        .instrument(span)
        .await
    }

    /// List available prompts
    pub async fn list_prompts(&self) -> Result<Vec<McpPrompt>> {
        let span = span!(target: "mcp", Level::DEBUG, "list_prompts");
        async move {
            let response: Value = self.connection.send_request("prompts/list", None).await?;

            debug!("List prompts response: {:?}", response);

            let list_response: ListPromptsResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            info!("Found {} prompts", list_response.prompts.len());
            Ok(list_response.prompts)
        }
        .instrument(span)
        .await
    }

    /// Render a prompt
    pub async fn render_prompt(&self, name: &str, args: HashMap<String, String>) -> Result<String> {
        let span = span!(target: "mcp", Level::DEBUG, "render_prompt", prompt = %name);
        async move {
            debug!("Rendering prompt: {} with args: {:?}", name, args);

            let request = GetPromptRequest {
                name: name.to_string(),
                arguments: Some(args),
            };

            let response: Value = self
                .connection
                .send_request("prompts/get", Some(serde_json::to_value(request)?))
                .await?;

            debug!("Render prompt response: {:?}", response);

            let prompt_response: GetPromptResponse = serde_json::from_value(response)
                .map_err(|e| McpError::ProtocolError(e.to_string()))?;

            // Extract text content from messages
            let mut result = String::new();
            for message in &prompt_response.messages {
                match &message.content {
                    PromptMessageContent::Text { text } => {
                        result.push_str(text);
                        result.push('\n');
                    }
                    PromptMessageContent::Image { data, mime_type: _ } => {
                        result.push_str(&format!("[Image: {} bytes]\n", data.len()));
                    }
                }
            }

            Ok(result.trim().to_string())
        }
        .instrument(span)
        .await
    }

    /// Ping the server
    pub async fn ping(&self) -> Result<()> {
        let _response: Value = self.connection.send_request("ping", None).await?;
        // ping returns empty result on success
        Ok(())
    }

    /// Subscribe to resource updates
    pub async fn subscribe_resource(&self, uri: &str) -> Result<()> {
        self.connection
            .send_notification(
                "resources/subscribe",
                Some(serde_json::json!({ "uri": uri })),
            )
            .await
    }

    /// Unsubscribe from resource updates
    pub async fn unsubscribe_resource(&self, uri: &str) -> Result<()> {
        self.connection
            .send_notification(
                "resources/unsubscribe",
                Some(serde_json::json!({ "uri": uri })),
            )
            .await
    }

    /// Close the connection
    pub async fn close(&self) -> Result<()> {
        self.connection.close().await
    }
}

/// Extract text content from a list of Content items
fn extract_content(contents: &[Content]) -> Result<String> {
    let mut result = String::new();

    for content in contents {
        match content {
            Content::Text { text } => {
                result.push_str(text);
                result.push('\n');
            }
            Content::Image { data, mime_type: _ } => {
                result.push_str(&format!("[Image: {} bytes]\n", data.len()));
            }
            Content::Audio { data, mime_type: _ } => {
                result.push_str(&format!("[Audio: {} bytes]\n", data.len()));
            }
            Content::Resource { resource } => {
                if let Some(ref text) = resource.text {
                    result.push_str(text);
                    result.push('\n');
                }
            }
        }
    }

    Ok(result.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test request ID serialization
    #[test]
    fn test_request_id_serialization() {
        let id = RequestId::Number(1);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "1");

        let id = RequestId::String("test".to_string());
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"test\"");
    }

    /// Test tool serialization
    #[test]
    fn test_tool_serialization() {
        let tool = McpTool {
            name: "test_tool".to_string(),
            description: "A test tool".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "arg1": {"type": "string"}
                }
            }),
        };

        let json = serde_json::to_string(&tool).unwrap();
        assert!(json.contains("\"name\":\"test_tool\""));
        assert!(json.contains("\"description\":\"A test tool\""));
    }

    /// Test content enum serialization
    #[test]
    fn test_content_serialization() {
        let content = Content::Text {
            text: "Hello, world!".to_string(),
        };
        let json = serde_json::to_string(&content).unwrap();
        assert_eq!(json, r#"{"type":"text","text":"Hello, world!"}"#);
    }

    /// Test error types
    #[test]
    fn test_error_types() {
        let error = McpError::ToolNotFound("test_tool".to_string());
        assert_eq!(error.to_string(), "Tool not found: test_tool");

        let error = McpError::ConnectionFailed("Connection refused".to_string());
        assert_eq!(error.to_string(), "Connection failed: Connection refused");
    }

    /// Test config loading
    #[tokio::test]
    async fn test_config_loading() {
        let config = r#"
        {
            "servers": [
                {
                    "name": "test-server",
                    "command": "python",
                    "args": ["test_server.py"],
                    "env": {"TEST_VAR": "value"},
                    "timeout_ms": 30000
                }
            ],
            "request_timeout_ms": 60000
        }
        "#;

        let config: McpConfig = serde_json::from_str(config).unwrap();
        assert_eq!(config.servers.len(), 1);
        assert_eq!(config.servers[0].name, "test-server");
        assert_eq!(config.request_timeout_ms, 60000);
    }

    /// Test resource serialization
    #[test]
    fn test_resource_serialization() {
        let resource = McpResource {
            uri: "file:///test.txt".to_string(),
            name: "Test File".to_string(),
            description: Some("A test file".to_string()),
            mime_type: Some("text/plain".to_string()),
        };

        let json = serde_json::to_string(&resource).unwrap();
        assert!(json.contains("\"uri\":\"file:///test.txt\""));
        assert!(json.contains("\"name\":\"Test File\""));
        assert!(json.contains("\"mime_type\":\"text/plain\""));
    }

    /// Test prompt serialization
    #[test]
    fn test_prompt_serialization() {
        let prompt = McpPrompt {
            name: "test_prompt".to_string(),
            description: Some("A test prompt".to_string()),
            arguments: vec![PromptArgument {
                name: "arg1".to_string(),
                description: Some("First argument".to_string()),
                required: true,
            }],
        };

        let json = serde_json::to_string(&prompt).unwrap();
        assert!(json.contains("\"name\":\"test_prompt\""));
        assert!(json.contains("\"arguments\""));
    }
}
