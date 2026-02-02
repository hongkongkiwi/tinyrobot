//! MCP Protocol Support (Native)
//!
//! Full Model Context Protocol implementation with:
//! - JSON-RPC 2.0 message handling
//! - Tool registration and invocation
//! - Resource management
//! - Prompt templates
//! - Sampling support
//! - Integration with tinyrobot tools registry

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info};

use crate::plugins::tools::{ToolInvokeContext, ToolInvokeResult, ToolsRegistry};

/// MCP protocol version
pub const MCP_VERSION: &str = "2024-11-05";

/// Server version
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Get server implementation info
pub fn server_info() -> ImplementationInfo {
    ImplementationInfo {
        name: "tinyrobot".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

/// Request identifier
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged)]
pub enum RequestId {
    Number(i64),
    String(String),
}

impl From<i64> for RequestId {
    fn from(n: i64) -> Self {
        RequestId::Number(n)
    }
}

impl From<String> for RequestId {
    fn from(s: String) -> Self {
        RequestId::String(s)
    }
}

impl From<&str> for RequestId {
    fn from(s: &str) -> Self {
        RequestId::String(s.to_string())
    }
}

/// MCP request envelope
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    /// JSON-RPC version (always "2.0")
    pub jsonrpc: String,
    /// Request ID
    pub id: RequestId,
    /// Method name
    pub method: String,
    /// Optional parameters
    #[serde(default)]
    pub params: Option<serde_json::Value>,
}

/// MCP response envelope
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Response {
    /// Successful response
    Success {
        jsonrpc: String,
        id: RequestId,
        result: serde_json::Value,
    },
    /// Error response
    Error {
        jsonrpc: String,
        id: RequestId,
        error: ErrorResponse,
    },
}

impl Response {
    /// Create a success response
    pub fn success(id: RequestId, result: serde_json::Value) -> Self {
        Response::Success {
            jsonrpc: "2.0".to_string(),
            id,
            result,
        }
    }

    /// Create an error response
    pub fn error(id: RequestId, error: ErrorResponse) -> Self {
        Response::Error {
            jsonrpc: "2.0".to_string(),
            id,
            error,
        }
    }

    /// Convert to JSON value
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::json!({}))
    }
}

/// Error response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorResponse {
    /// Error code
    pub code: i32,
    /// Error message
    pub message: String,
    /// Optional error data
    #[serde(default)]
    pub data: Option<serde_json::Value>,
}

impl ErrorResponse {
    /// Parse error
    pub fn parse_error(msg: impl Into<String>) -> Self {
        Self {
            code: -32700,
            message: msg.into(),
            data: None,
        }
    }

    /// Invalid request
    pub fn invalid_request(msg: impl Into<String>) -> Self {
        Self {
            code: -32600,
            message: msg.into(),
            data: None,
        }
    }

    /// Method not found
    pub fn method_not_found(method: impl Into<String>) -> Self {
        Self {
            code: -32601,
            message: format!("Method not found: {}", method.into()),
            data: None,
        }
    }

    /// Invalid params
    pub fn invalid_params(msg: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: msg.into(),
            data: None,
        }
    }

    /// Internal error
    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self {
            code: -32603,
            message: msg.into(),
            data: None,
        }
    }

    /// Tool execution error
    pub fn tool_error(msg: impl Into<String>) -> Self {
        Self {
            code: -32000,
            message: msg.into(),
            data: None,
        }
    }
}

/// Initialize request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitializeRequest {
    /// Protocol version
    pub protocol_version: String,
    /// Client capabilities
    pub capabilities: ClientCapabilities,
    /// Client information
    pub client_info: ImplementationInfo,
}

/// Client capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClientCapabilities {
    /// Experimental capabilities
    #[serde(default)]
    pub experimental: HashMap<String, serde_json::Value>,
}

/// Implementation info
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImplementationInfo {
    /// Name
    pub name: String,
    /// Version
    pub version: String,
}

/// Initialize response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitializeResponse {
    /// Protocol version
    pub protocol_version: String,
    /// Server capabilities
    pub capabilities: ServerCapabilities,
    /// Server info
    pub server_info: ImplementationInfo,
}

/// Server capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ServerCapabilities {
    /// Experimental capabilities
    #[serde(default)]
    pub experimental: HashMap<String, serde_json::Value>,
    /// Prompt capabilities
    #[serde(default)]
    pub prompts: Option<PromptCapabilities>,
    /// Resource capabilities
    #[serde(default)]
    pub resources: Option<ResourceCapabilities>,
    /// Tool capabilities
    #[serde(default)]
    pub tools: Option<ToolCapabilities>,
    /// Sampling capabilities
    #[serde(default)]
    pub sampling: Option<SamplingCapabilities>,
}

/// Prompt capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PromptCapabilities {
    /// List prompts
    #[serde(default)]
    pub list: Option<ListPromptsCapability>,
}

/// List prompts capability
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListPromptsCapability {}

/// Resource capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResourceCapabilities {
    /// Subscribe to resources
    #[serde(default)]
    pub subscribe: Option<bool>,
    /// List resources
    #[serde(default)]
    pub list: Option<ListResourcesCapability>,
}

/// List resources capability
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListResourcesCapability {}

/// Tool capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCapabilities {
    /// List tools
    #[serde(default)]
    pub list: Option<ListToolsCapability>,
}

/// List tools capability
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ListToolsCapability {}

/// Sampling capabilities
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SamplingCapabilities {}

/// Tool definition (matches MCP spec)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tool {
    /// Tool name
    pub name: String,
    /// Tool description
    pub description: String,
    /// Input schema
    pub input_schema: serde_json::Value,
}

/// List tools request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListToolsRequest {}

/// List tools response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListToolsResponse {
    pub tools: Vec<Tool>,
    #[serde(default)]
    pub _meta: Option<serde_json::Value>,
}

/// Call tool request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<serde_json::Value>,
}

/// Call tool result content
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Content {
    /// Text content
    #[serde(rename = "text")]
    Text { text: String },
    /// Image content
    #[serde(rename = "image")]
    Image { data: String, mime_type: String },
    /// Audio content
    #[serde(rename = "audio")]
    Audio { data: String, mime_type: String },
    /// Resource content
    #[serde(rename = "resource")]
    Resource { resource: ResourceContent },
}

/// Resource content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceContent {
    pub uri: String,
    pub mime_type: String,
    pub text: Option<String>,
    pub blob: Option<String>,
}

/// Call tool response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToolResponse {
    pub content: Vec<Content>,
    #[serde(default)]
    pub is_error: Option<bool>,
    _meta: Option<serde_json::Value>,
}

/// List resources request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListResourcesRequest {}

/// Resource definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Resource {
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    pub mime_type: Option<String>,
}

/// List resources response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListResourcesResponse {
    pub resources: Vec<Resource>,
    #[serde(default)]
    pub _meta: Option<serde_json::Value>,
}

/// Read resource request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceRequest {
    pub uri: String,
}

/// Read resource response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResourceResponse {
    pub contents: Vec<ResourceContent>,
}

/// List prompts request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListPromptsRequest {}

/// Prompt definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prompt {
    pub name: String,
    pub description: Option<String>,
    pub arguments: Vec<PromptArgument>,
}

/// Prompt argument
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptArgument {
    pub name: String,
    pub description: Option<String>,
    pub required: bool,
}

/// List prompts response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListPromptsResponse {
    pub prompts: Vec<Prompt>,
    #[serde(default)]
    pub _meta: Option<serde_json::Value>,
}

/// Get prompt request
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptRequest {
    pub name: String,
    #[serde(default)]
    pub arguments: Option<HashMap<String, String>>,
}

/// Get prompt response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPromptResponse {
    pub description: Option<String>,
    pub messages: Vec<PromptMessage>,
}

/// Prompt message
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptMessage {
    pub role: String, // "user" or "assistant"
    pub content: PromptMessageContent,
}

/// Prompt message content
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PromptMessageContent {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { data: String, mime_type: String },
}

/// Tool output from execution
#[derive(Debug, Clone)]
pub struct ToolOutput {
    /// The result content
    pub content: String,
    /// Whether the execution was successful
    pub success: bool,
}

impl ToolOutput {
    /// Create a successful output
    pub fn success(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            success: true,
        }
    }

    /// Create an error output
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: message.into(),
            success: false,
        }
    }
}

/// MCP Server with tools registry integration
///
/// This is the main MCP server implementation that bridges MCP protocol
/// with tinyrobot's internal tools system.
#[derive(Debug)]
pub struct McpServer {
    /// Server info
    server_info: ImplementationInfo,
    /// Capabilities
    capabilities: ServerCapabilities,
    /// Registered tools (MCP format)
    tools: HashMap<String, Tool>,
    /// Registered resources
    resources: HashMap<String, Resource>,
    /// Registered prompts
    prompts: HashMap<String, Prompt>,
    /// Tools registry reference for execution
    tools_registry: Option<Arc<ToolsRegistry>>,
    /// Request channel for async handling
    request_tx: mpsc::Sender<Request>,
    /// Response receiver for async responses
    response_rx: Option<mpsc::Receiver<Response>>,
    /// Session key for tool invocations
    session_key: String,
}

impl McpServer {
    /// Create a new MCP server with default info
    pub fn new() -> Self {
        Self::with_info(server_info())
    }

    /// Create a new MCP server with custom info
    pub fn with_info(server_info: ImplementationInfo) -> Self {
        let (request_tx, request_rx) = mpsc::channel(100);
        let (response_tx, response_rx) = mpsc::channel(100);

        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(ToolCapabilities {
            list: Some(ListToolsCapability {}),
        });
        capabilities.resources = Some(ResourceCapabilities {
            subscribe: Some(false),
            list: Some(ListResourcesCapability {}),
        });
        capabilities.prompts = Some(PromptCapabilities {
            list: Some(ListPromptsCapability {}),
        });

        let server = Self {
            server_info,
            capabilities,
            tools: HashMap::new(),
            resources: HashMap::new(),
            prompts: HashMap::new(),
            tools_registry: None,
            request_tx,
            response_rx: Some(response_rx),
            session_key: "mcp-session".to_string(),
        };

        // Start the request handler
        Self::spawn_request_handler(request_rx, response_tx);

        server
    }

    /// Set the tools registry for tool execution
    pub fn set_tools_registry(&mut self, registry: Arc<ToolsRegistry>) {
        self.tools_registry = Some(registry);
    }

    /// Set the session key for tool invocations
    pub fn set_session_key(&mut self, session_key: String) {
        self.session_key = session_key;
    }

    /// Spawn the request handler loop
    fn spawn_request_handler(
        mut request_rx: mpsc::Receiver<Request>,
        response_tx: mpsc::Sender<Response>,
    ) {
        tokio::spawn(async move {
            while let Some(request) = request_rx.recv().await {
                let response = Self::handle_request_sync(request).await;
                if let Err(e) = response_tx.send(response).await {
                    tracing::error!("Failed to send MCP response: {}", e);
                    break;
                }
            }
        });
    }

    /// Synchronous request handler (for use in spawn)
    async fn handle_request_sync(request: Request) -> Response {
        let id = request.id.clone();
        let method = request.method.clone();

        // For now, return a basic response - actual handling is in handle_request
        match method.as_str() {
            "initialize" => Response::success(
                id,
                serde_json::json!({
                    "protocolVersion": MCP_VERSION,
                    "capabilities": {},
                    "serverInfo": {
                        "name": "tinyrobot",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "ping" => Response::success(id, serde_json::json!({})),
            _ => Response::error(id, ErrorResponse::method_not_found(method)),
        }
    }

    /// Register a tool
    pub fn register_tool(&mut self, tool: Tool) {
        self.tools.insert(tool.name.clone(), tool);
    }

    /// Register a resource
    pub fn register_resource(&mut self, resource: Resource) {
        self.resources.insert(resource.uri.clone(), resource);
    }

    /// Register a prompt
    pub fn register_prompt(&mut self, prompt: Prompt) {
        self.prompts.insert(prompt.name.clone(), prompt);
    }

    /// Get all registered tools
    pub fn tools(&self) -> &HashMap<String, Tool> {
        &self.tools
    }

    /// Get all registered tool names
    pub fn tool_names(&self) -> Vec<String> {
        self.tools.keys().cloned().collect()
    }

    /// Sync tools from the tools registry
    pub fn sync_tools_from_registry(&mut self, registry: &ToolsRegistry) {
        let definitions = registry.list_tools();
        self.tools.clear();

        for def in definitions {
            let input_schema: serde_json::Value =
                serde_json::from_str(&def.input_schema).unwrap_or_else(|_| serde_json::json!({}));

            let tool = Tool {
                name: def.name.clone(),
                description: def.description.clone(),
                input_schema,
            };
            self.tools.insert(tool.name.clone(), tool);
        }

        tracing::info!("Synced {} tools from registry to MCP", self.tools.len());
    }

    /// Handle a request
    pub async fn handle_request(&mut self, request: Request) -> Response {
        let id = request.id.clone();
        let method = request.method.clone();

        match method.as_str() {
            "initialize" => self.handle_initialize(id).await,
            "notifications/initialized" => self.handle_initialized(id).await,
            "tools/list" => self.handle_list_tools(id).await,
            "tools/call" => self.handle_call_tool(request, id).await,
            "resources/list" => self.handle_list_resources(id).await,
            "resources/read" => self.handle_read_resource(request, id).await,
            "prompts/list" => self.handle_list_prompts(id).await,
            "ping" => self.handle_ping(id).await,
            _ => Response::error(id, ErrorResponse::method_not_found(method)),
        }
    }

    async fn handle_initialize(&self, id: RequestId) -> Response {
        let response = InitializeResponse {
            protocol_version: MCP_VERSION.to_string(),
            capabilities: self.capabilities.clone(),
            server_info: self.server_info.clone(),
        };

        Response::success(id, serde_json::to_value(response).unwrap_or_default())
    }

    async fn handle_initialized(&self, id: RequestId) -> Response {
        tracing::info!("MCP client initialized and ready");
        Response::success(id, serde_json::json!({}))
    }

    async fn handle_list_tools(&self, id: RequestId) -> Response {
        let tools: Vec<Tool> = self.tools.values().cloned().collect();
        let response = ListToolsResponse { tools, _meta: None };
        Response::success(id, serde_json::to_value(response).unwrap_or_default())
    }

    async fn handle_call_tool(&mut self, request: Request, id: RequestId) -> Response {
        let params: Option<CallToolRequest> = request
            .params
            .clone()
            .map(|p| serde_json::from_value(p).ok())
            .flatten();

        if let Some(call) = params {
            if let Some(_tool) = self.tools.get(&call.name) {
                let result = self.execute_tool(&call.name, call.arguments).await;

                match result {
                    Ok(output) => {
                        let content = Content::Text {
                            text: output.content.clone(),
                        };
                        let response = CallToolResponse {
                            content: vec![content],
                            is_error: if output.success { None } else { Some(true) },
                            _meta: None,
                        };
                        Response::success(id, serde_json::to_value(response).unwrap_or_default())
                    }
                    Err(e) => Response::error(id, ErrorResponse::tool_error(e)),
                }
            } else {
                Response::error(id, ErrorResponse::method_not_found(&call.name))
            }
        } else {
            Response::error(id, ErrorResponse::invalid_params("Invalid tool call"))
        }
    }

    async fn handle_list_resources(&self, id: RequestId) -> Response {
        let resources: Vec<Resource> = self.resources.values().cloned().collect();
        let response = ListResourcesResponse {
            resources,
            _meta: None,
        };
        Response::success(id, serde_json::to_value(response).unwrap_or_default())
    }

    async fn handle_read_resource(&self, request: Request, id: RequestId) -> Response {
        let params: Option<ReadResourceRequest> = request
            .params
            .clone()
            .map(|p| serde_json::from_value(p).ok())
            .flatten();

        if let Some(read) = params {
            if let Some(resource) = self.resources.get(&read.uri) {
                let content = ResourceContent {
                    uri: resource.uri.clone(),
                    mime_type: resource.mime_type.clone().unwrap_or_default(),
                    text: None,
                    blob: None,
                };
                let response = ReadResourceResponse {
                    contents: vec![content],
                };
                Response::success(id, serde_json::to_value(response).unwrap_or_default())
            } else {
                Response::error(id, ErrorResponse::invalid_params("Resource not found"))
            }
        } else {
            Response::error(id, ErrorResponse::invalid_params("Invalid resource read"))
        }
    }

    async fn handle_list_prompts(&self, id: RequestId) -> Response {
        let prompts: Vec<Prompt> = self.prompts.values().cloned().collect();
        let response = ListPromptsResponse {
            prompts,
            _meta: None,
        };
        Response::success(id, serde_json::to_value(response).unwrap_or_default())
    }

    async fn handle_ping(&self, id: RequestId) -> Response {
        Response::success(id, serde_json::json!({}))
    }

    /// Execute a tool via the tools registry
    async fn execute_tool(
        &self,
        name: &str,
        args: Option<serde_json::Value>,
    ) -> Result<ToolOutput, String> {
        if let Some(ref registry) = self.tools_registry {
            let args_value = args.unwrap_or_else(|| serde_json::json!({}));

            let ctx = ToolInvokeContext {
                agent_id: None,
                session_key: self.session_key.clone(),
                message_channel: None,
                account_id: None,
                sandboxed: false,
                dry_run: false,
            };

            match registry.invoke(name, args_value, &ctx) {
                ToolInvokeResult::Success { result, .. } => {
                    let content =
                        serde_json::to_string(&result).unwrap_or_else(|_| "null".to_string());
                    Ok(ToolOutput::success(content))
                }
                ToolInvokeResult::Error { error, .. } => Ok(ToolOutput::error(error.message)),
            }
        } else {
            // Fallback if no registry set
            Ok(ToolOutput::error("Tools registry not configured"))
        }
    }
}

impl Default for McpServer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_request_serialization() {
        let request = Request {
            jsonrpc: "2.0".to_string(),
            id: RequestId::Number(1),
            method: "tools/list".to_string(),
            params: None,
        };
        let json = serde_json::to_string(&request).unwrap();
        assert!(json.contains("\"method\":\"tools/list\""));
    }

    #[test]
    fn test_error_response_codes() {
        assert_eq!(ErrorResponse::parse_error("test").code, -32700);
        assert_eq!(ErrorResponse::invalid_request("test").code, -32600);
        assert_eq!(ErrorResponse::method_not_found("test").code, -32601);
        assert_eq!(ErrorResponse::invalid_params("test").code, -32602);
        assert_eq!(ErrorResponse::internal_error("test").code, -32603);
    }

    #[test]
    fn test_tool_schema() {
        let tool = Tool {
            name: "time".to_string(),
            description: "Get current time".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        };
        let json = serde_json::to_string(&tool).unwrap();
        assert!(json.contains("\"name\":\"time\""));
    }
}
