//! WIT bindgen integration
//!
//! Generates and implements bindings from the WIT interface definition
//! in wit/plugin.wit. This module provides the bridge between the host
//! (Rust gateway) and guest (WASM plugins).

use parking_lot::Mutex;
use std::sync::Arc;
use thiserror::Error;

use crate::credentials::CredentialBackend;

use super::host::{
    CommandResult, DbRow, DirEntry, EmailAttachment, EmailMessage, EmailRecipient, EnvVar,
    HostError, HttpRequest, HttpResponse, MediaFetchResult, PluginHostContext, ProcessInfo,
    SmtpSendResult, StreamChunk,
};

/// Binding errors
#[derive(Error, Debug)]
pub enum BindingError {
    #[error("Plugin not found: {0}")]
    PluginNotFound(String),

    #[error("Plugin kind mismatch: expected {expected}, got {actual}")]
    KindMismatch { expected: String, actual: String },

    #[error("Instantiation error: {0}")]
    InstantiationError(String),

    #[error("Function call error: {0}")]
    CallError(String),

    #[error("Host error: {0}")]
    HostError(#[from] HostError),

    #[error("JSON error: {0}")]
    JsonError(#[from] serde_json::Error),

    #[error("Wasmtime error: {0}")]
    WasmtimeError(String),
}

/// Plugin error returned from WASM functions
#[derive(Debug, Clone)]
pub struct PluginError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for PluginError {}

/// Message delivery result from channel plugins
#[derive(Debug, Clone)]
pub struct DeliveryResult {
    pub ok: bool,
    pub message_id: Option<String>,
    pub error: Option<String>,
    pub retryable: bool,
    /// Channel-specific conversation identifier (e.g., WhatsApp conversation ID)
    pub conversation_id: Option<String>,
    /// Recipient JID (Jabber ID) for XMPP-based channels
    pub to_jid: Option<String>,
    /// Poll identifier when the message is a poll
    pub poll_id: Option<String>,
}

/// Chat type supported by channels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatType {
    Dm,
    Group,
    Channel,
    Thread,
}

/// Channel information
#[derive(Debug, Clone)]
pub struct ChannelInfo {
    pub id: String,
    pub label: String,
    pub selection_label: String,
    pub docs_path: String,
    pub blurb: String,
    pub order: u32,
}

/// Channel capabilities
#[derive(Debug, Clone, Default)]
pub struct ChannelCapabilities {
    pub chat_types: Vec<ChatType>,
    pub polls: bool,
    pub reactions: bool,
    pub edit: bool,
    pub unsend: bool,
    pub reply: bool,
    pub effects: bool,
    pub group_management: bool,
    pub threads: bool,
    pub media: bool,
    pub native_commands: bool,
    pub block_streaming: bool,
}

/// Outbound message context
#[derive(Debug, Clone)]
pub struct OutboundContext {
    pub to: String,
    pub text: String,
    pub media_url: Option<String>,
    pub gif_playback: bool,
    pub reply_to_id: Option<String>,
    pub thread_id: Option<String>,
    pub account_id: Option<String>,
}

/// Tool definition
#[derive(Debug, Clone)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: String,
}

/// Tool context
#[derive(Debug, Clone)]
pub struct ToolContext {
    pub agent_id: Option<String>,
    pub session_key: Option<String>,
    pub message_channel: Option<String>,
    pub sandboxed: bool,
}

/// Tool result
#[derive(Debug, Clone)]
pub struct ToolResult {
    pub success: bool,
    pub result: Option<String>,
    pub error: Option<String>,
}

/// Webhook request
#[derive(Debug, Clone)]
pub struct WebhookRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub query: Option<String>,
}

/// Webhook response
#[derive(Debug, Clone)]
pub struct WebhookResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// Hook event
#[derive(Debug, Clone)]
pub struct HookEvent {
    pub hook_name: String,
    pub payload: String,
}

/// Hook result
#[derive(Debug, Clone)]
pub struct HookResult {
    pub handled: bool,
    pub cancel: bool,
    pub modified_payload: Option<String>,
}

/// Outgoing webhook send configuration
#[derive(Debug, Clone)]
pub struct OutgoingWebhookConfig {
    /// Webhook URL
    pub url: String,
    /// HTTP method (default: POST)
    pub method: String,
    /// Headers to include
    pub headers: Vec<(String, String)>,
    /// Request body
    pub body: Option<Vec<u8>>,
    /// Query parameters
    pub query: Vec<(String, String)>,
    /// Timeout in milliseconds
    pub timeout_ms: u32,
    /// Number of retries
    pub retries: u32,
    /// Retry delay in milliseconds
    pub retry_delay_ms: u64,
    /// Secret for HMAC signature (optional)
    pub secret: Option<String>,
    /// Signature header name
    pub signature_header: String,
    /// Signature format
    pub signature_format: SignatureFormat,
}

/// Signature format for HMAC
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureFormat {
    HexLower,
    HexUpper,
    Base64,
}

impl Default for SignatureFormat {
    fn default() -> Self {
        SignatureFormat::HexLower
    }
}

/// Outgoing webhook send result
#[derive(Debug, Clone)]
pub struct OutgoingWebhookResult {
    /// Whether the request was successful
    pub ok: bool,
    /// HTTP status code
    pub status_code: Option<u16>,
    /// Response body (truncated to 10KB)
    pub response_body: Option<String>,
    /// Number of attempts made
    pub attempts: u32,
    /// Duration in milliseconds
    pub duration_ms: u64,
    /// Error message if failed
    pub error: Option<String>,
    /// Delivery ID
    pub delivery_id: String,
}

/// Webhook registration configuration
#[derive(Debug, Clone)]
pub struct WebhookRegistration {
    /// Webhook path (relative to plugin namespace)
    pub path: String,
    /// HTTP methods allowed
    pub methods: Vec<String>,
    /// Secret for signature verification
    pub secret: Option<String>,
    /// Signature header name
    pub signature_header: String,
    /// Description
    pub description: Option<String>,
}

/// Webhook registration result
#[derive(Debug, Clone)]
pub struct WebhookRegistrationResult {
    /// Whether registration was successful
    pub ok: bool,
    /// Webhook ID if successful
    pub webhook_id: Option<String>,
    /// Full path for the webhook
    pub full_path: Option<String>,
    /// Error message if failed
    pub error: Option<String>,
}

/// Stream info for streaming operations
#[derive(Debug, Clone)]
pub struct StreamInfo {
    pub id: String,
    pub size_hint: u64,
}

/// Plugin instance trait for channel plugins
pub trait ChannelPluginInstance: Send + Sync {
    /// Get channel info
    fn get_info(&self) -> Result<ChannelInfo, BindingError>;

    /// Get channel capabilities
    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError>;

    /// Send a text message
    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError>;

    /// Send a media message
    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError>;
}

/// Plugin instance trait for tool plugins
pub trait ToolPluginInstance: Send + Sync {
    /// Get tool definitions
    fn get_definitions(&self) -> Result<Vec<ToolDefinition>, BindingError>;

    /// Invoke a tool
    fn invoke(
        &self,
        name: &str,
        params: &str,
        ctx: ToolContext,
    ) -> Result<ToolResult, BindingError>;
}

/// Plugin instance trait for webhook plugins
pub trait WebhookPluginInstance: Send + Sync {
    /// Get webhook paths
    fn get_paths(&self) -> Result<Vec<String>, BindingError>;

    /// Handle a webhook request
    fn handle(&self, req: WebhookRequest) -> Result<WebhookResponse, BindingError>;
}

/// Plugin instance trait for service plugins
pub trait ServicePluginInstance: Send + Sync {
    /// Start the service
    fn start(&self) -> Result<(), BindingError>;

    /// Stop the service
    fn stop(&self) -> Result<(), BindingError>;

    /// Health check
    fn health(&self) -> Result<bool, BindingError>;
}

/// Plugin instance trait for hook plugins
pub trait HookPluginInstance: Send + Sync {
    /// Get hooks this plugin handles
    fn get_hooks(&self) -> Result<Vec<String>, BindingError>;

    /// Handle a hook event
    fn handle(&self, event: HookEvent) -> Result<HookResult, BindingError>;
}

/// Host implementation for WIT bindings
///
/// This struct implements the host interface that plugins call into.
/// It wraps a PluginHostContext and provides the actual implementations
/// of the host functions defined in wit/plugin.wit.
pub struct WitHost<B: CredentialBackend + 'static> {
    ctx: Arc<PluginHostContext<B>>,
}

impl<B: CredentialBackend + 'static> WitHost<B> {
    pub fn new(ctx: Arc<PluginHostContext<B>>) -> Self {
        Self { ctx }
    }

    // ============== Logging ==============

    pub fn log_debug(&self, message: &str) {
        if let Err(e) = self.ctx.log_debug(message) {
            tracing::trace!(error = %e, "Failed to log debug message from plugin");
        }
    }

    pub fn log_info(&self, message: &str) {
        if let Err(e) = self.ctx.log_info(message) {
            tracing::trace!(error = %e, "Failed to log info message from plugin");
        }
    }

    pub fn log_warn(&self, message: &str) {
        if let Err(e) = self.ctx.log_warn(message) {
            tracing::trace!(error = %e, "Failed to log warn message from plugin");
        }
    }

    pub fn log_error(&self, message: &str) {
        if let Err(e) = self.ctx.log_error(message) {
            tracing::trace!(error = %e, "Failed to log error message from plugin");
        }
    }

    // ============== Config ==============

    pub fn config_get(&self, key: &str) -> Option<String> {
        match self.ctx.config_get(key) {
            Ok(value) => value,
            Err(e) => {
                tracing::debug!(
                    plugin_id = %self.ctx.plugin_id(),
                    key = %key,
                    error = %e,
                    "Config get failed"
                );
                None
            }
        }
    }

    // ============== Credentials ==============

    pub async fn credential_get(&self, key: &str) -> Option<String> {
        match self.ctx.credential_get(key).await {
            Ok(value) => value,
            Err(e) => {
                tracing::debug!(
                    plugin_id = %self.ctx.plugin_id(),
                    key = %key,
                    error = %e,
                    "Credential get failed"
                );
                None
            }
        }
    }

    pub async fn credential_set(&self, key: &str, value: &str) -> bool {
        match self.ctx.credential_set(key, value).await {
            Ok(success) => success,
            Err(e) => {
                tracing::debug!(
                    plugin_id = %self.ctx.plugin_id(),
                    key = %key,
                    error = %e,
                    "Credential set failed"
                );
                false
            }
        }
    }

    // ============== HTTP ==============

    pub async fn http_fetch(&self, req: HttpRequest) -> Result<HttpResponse, String> {
        self.ctx.http_fetch(req).await.map_err(|e| e.to_string())
    }

    // ============== Media ==============

    pub async fn media_fetch(
        &self,
        url: &str,
        max_bytes: Option<u64>,
        timeout_ms: Option<u32>,
    ) -> MediaFetchResult {
        match self.ctx.media_fetch(url, max_bytes, timeout_ms).await {
            Ok(result) => result,
            Err(e) => MediaFetchResult {
                ok: false,
                local_path: None,
                mime_type: None,
                size: None,
                error: Some(e.to_string()),
            },
        }
    }

    // ============== Command Execution ==============

    pub async fn execute_command(
        &self,
        cmd: &str,
        args: Vec<String>,
        timeout_ms: u32,
    ) -> Result<CommandResult, String> {
        self.ctx
            .execute_command(cmd, args, timeout_ms)
            .await
            .map_err(|e| e.to_string())
    }

    // ============== File Operations ==============

    pub async fn read_file(&self, path: &str, offset: u64, limit: u64) -> Result<String, String> {
        self.ctx
            .read_file(path, offset, limit)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn write_file(&self, path: &str, content: &str) -> Result<bool, String> {
        self.ctx
            .write_file(path, content)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn list_directory(&self, path: &str) -> Result<Vec<DirEntry>, String> {
        self.ctx
            .list_directory(path)
            .await
            .map_err(|e| e.to_string())
    }

    pub fn path_exists(&self, path: &str) -> bool {
        self.ctx.path_exists(path)
    }

    pub async fn create_directory(&self, path: &str) -> Result<bool, String> {
        self.ctx
            .create_directory(path)
            .await
            .map_err(|e| e.to_string())
    }

    // ============== Database Operations ==============

    pub async fn db_connect(
        &self,
        provider: &str,
        connection_string: &str,
    ) -> Result<String, String> {
        self.ctx
            .db_connect(provider, connection_string)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn db_query(&self, connection_id: &str, query: &str) -> Result<Vec<DbRow>, String> {
        self.ctx
            .db_query(connection_id, query)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn db_disconnect(&self, connection_id: &str) -> Result<bool, String> {
        self.ctx
            .db_disconnect(connection_id)
            .await
            .map_err(|e| e.to_string())
    }

    // ============== Subprocess Operations ==============

    pub async fn spawn_process(&self, command: &str, args: Vec<String>) -> Result<String, String> {
        self.ctx
            .spawn_process(command, args)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn process_send_input(&self, process_id: &str, input: &str) -> Result<bool, String> {
        self.ctx
            .process_send_input(process_id, input)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn process_read_output(
        &self,
        process_id: &str,
        timeout_ms: u32,
    ) -> Result<String, String> {
        self.ctx
            .process_read_output(process_id, timeout_ms)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn process_wait(&self, process_id: &str, timeout_ms: u32) -> Result<i32, String> {
        self.ctx
            .process_wait(process_id, timeout_ms)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn process_kill(&self, process_id: &str) -> Result<bool, String> {
        self.ctx
            .process_kill(process_id)
            .await
            .map_err(|e| e.to_string())
    }

    pub fn process_info(&self, process_id: &str) -> Option<ProcessInfo> {
        self.ctx.process_info(process_id)
    }

    // ============== Environment Operations ==============

    pub fn env_get(&self, key: &str) -> Option<String> {
        self.ctx.env_get(key)
    }

    pub fn env_set(&self, key: &str, value: &str) -> bool {
        self.ctx.env_set(key, value)
    }

    pub fn env_list(&self) -> Vec<EnvVar> {
        self.ctx.env_list()
    }

    // ============== Stream Operations ==============

    pub fn stream_create(&self, size_hint: u64) -> Result<String, String> {
        self.ctx.stream_create(size_hint).map_err(|e| e.to_string())
    }

    pub fn stream_write(&self, stream_id: &str, chunk: &str) -> Result<u64, String> {
        self.ctx
            .stream_write(stream_id, chunk)
            .map_err(|e| e.to_string())
    }

    pub fn stream_read(&self, stream_id: &str, max_bytes: u64) -> Result<String, String> {
        self.ctx
            .stream_read(stream_id, max_bytes)
            .map_err(|e| e.to_string())
    }

    pub fn stream_close(&self, stream_id: &str) -> Result<bool, String> {
        self.ctx.stream_close(stream_id).map_err(|e| e.to_string())
    }

    pub fn stream_chunk(&self, stream_id: &str) -> Option<StreamChunk> {
        self.ctx.stream_chunk(stream_id)
    }

    // ============== Webhook Operations ==============

    /// Send an outgoing webhook with retry logic and signature support
    pub async fn webhook_send(
        &self,
        url: &str,
        method: &str,
        body: Option<&[u8]>,
        headers: Vec<(String, String)>,
        secret: Option<&str>,
        signature_header: &str,
    ) -> Result<OutgoingWebhookResult, String> {
        self.ctx
            .webhook_send(url, method, body, &headers, secret, signature_header)
            .await
            .map_err(|e| e.to_string())
    }

    /// Register an incoming webhook endpoint
    pub fn webhook_register(
        &self,
        path: &str,
        methods: Vec<String>,
        secret: Option<&str>,
        signature_header: &str,
        description: Option<&str>,
    ) -> Result<(String, String), String> {
        self.ctx
            .webhook_register(path, &methods, secret, signature_header, description)
            .map_err(|e| e.to_string())
    }

    /// Unregister a webhook endpoint
    pub fn webhook_unregister(&self, webhook_id: &str) -> Result<bool, String> {
        self.ctx
            .webhook_unregister(webhook_id)
            .map(|_| true)
            .map_err(|e| e.to_string())
    }

    /// List all webhooks registered by this plugin
    pub fn webhook_list(&self) -> Vec<super::net::RegisteredWebhook> {
        self.ctx.webhook_list()
    }

    // ============== SMTP Functions ==============

    pub async fn smtp_send(&self, message: EmailMessage) -> SmtpSendResult {
        match self.ctx.smtp_send(message).await {
            Ok(result) => result,
            Err(e) => SmtpSendResult {
                ok: false,
                message_id: None,
                error: Some(e.to_string()),
            },
        }
    }
}

/// Plugin registry tracks all loaded plugin instances
pub struct PluginRegistry {
    /// Channel plugin instances
    channel_plugins: Mutex<Vec<(String, Arc<dyn ChannelPluginInstance>)>>,
    /// Tool plugin instances
    tool_plugins: Mutex<Vec<(String, Arc<dyn ToolPluginInstance>)>>,
    /// Webhook plugin instances
    webhook_plugins: Mutex<Vec<(String, Arc<dyn WebhookPluginInstance>)>>,
    /// Service plugin instances
    service_plugins: Mutex<Vec<(String, Arc<dyn ServicePluginInstance>)>>,
    /// Hook plugin instances
    hook_plugins: Mutex<Vec<(String, Arc<dyn HookPluginInstance>)>>,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self {
            channel_plugins: Mutex::new(Vec::new()),
            tool_plugins: Mutex::new(Vec::new()),
            webhook_plugins: Mutex::new(Vec::new()),
            service_plugins: Mutex::new(Vec::new()),
            hook_plugins: Mutex::new(Vec::new()),
        }
    }

    /// Register a channel plugin
    pub fn register_channel(&self, id: String, instance: Arc<dyn ChannelPluginInstance>) {
        let mut plugins = self.channel_plugins.lock();
        plugins.push((id, instance));
    }

    /// Register a tool plugin
    pub fn register_tool(&self, id: String, instance: Arc<dyn ToolPluginInstance>) {
        let mut plugins = self.tool_plugins.lock();
        plugins.push((id, instance));
    }

    /// Register a webhook plugin
    pub fn register_webhook(&self, id: String, instance: Arc<dyn WebhookPluginInstance>) {
        let mut plugins = self.webhook_plugins.lock();
        plugins.push((id, instance));
    }

    /// Register a service plugin
    pub fn register_service(&self, id: String, instance: Arc<dyn ServicePluginInstance>) {
        let mut plugins = self.service_plugins.lock();
        plugins.push((id, instance));
    }

    /// Register a hook plugin
    pub fn register_hook(&self, id: String, instance: Arc<dyn HookPluginInstance>) {
        let mut plugins = self.hook_plugins.lock();
        plugins.push((id, instance));
    }

    /// Get all channel plugins
    pub fn get_channels(&self) -> Vec<(String, Arc<dyn ChannelPluginInstance>)> {
        self.channel_plugins.lock().clone()
    }

    /// Get a channel plugin by ID
    pub fn get_channel(&self, id: &str) -> Option<Arc<dyn ChannelPluginInstance>> {
        let plugins = self.channel_plugins.lock();
        plugins
            .iter()
            .find(|(pid, _)| pid == id)
            .map(|(_, p)| p.clone())
    }

    /// Get all tool plugins
    pub fn get_tools(&self) -> Vec<(String, Arc<dyn ToolPluginInstance>)> {
        self.tool_plugins.lock().clone()
    }

    /// Get a tool plugin by ID
    pub fn get_tool(&self, id: &str) -> Option<Arc<dyn ToolPluginInstance>> {
        let plugins = self.tool_plugins.lock();
        plugins
            .iter()
            .find(|(pid, _)| pid == id)
            .map(|(_, p)| p.clone())
    }

    /// Get all webhook plugins
    pub fn get_webhooks(&self) -> Vec<(String, Arc<dyn WebhookPluginInstance>)> {
        self.webhook_plugins.lock().clone()
    }

    /// Get a webhook plugin by ID
    pub fn get_webhook(&self, id: &str) -> Option<Arc<dyn WebhookPluginInstance>> {
        let plugins = self.webhook_plugins.lock();
        plugins
            .iter()
            .find(|(pid, _)| pid == id)
            .map(|(_, p)| p.clone())
    }

    /// Get all service plugins
    pub fn get_services(&self) -> Vec<(String, Arc<dyn ServicePluginInstance>)> {
        self.service_plugins.lock().clone()
    }

    /// Get all hook plugins
    pub fn get_hooks(&self) -> Vec<(String, Arc<dyn HookPluginInstance>)> {
        self.hook_plugins.lock().clone()
    }

    /// Unregister a plugin by ID
    pub fn unregister(&self, id: &str) {
        {
            let mut plugins = self.channel_plugins.lock();
            plugins.retain(|(pid, _)| pid != id);
        }
        {
            let mut plugins = self.tool_plugins.lock();
            plugins.retain(|(pid, _)| pid != id);
        }
        {
            let mut plugins = self.webhook_plugins.lock();
            plugins.retain(|(pid, _)| pid != id);
        }
        {
            let mut plugins = self.service_plugins.lock();
            plugins.retain(|(pid, _)| pid != id);
        }
        {
            let mut plugins = self.hook_plugins.lock();
            plugins.retain(|(pid, _)| pid != id);
        }
    }

    /// Get count of all registered plugins
    pub fn count(&self) -> usize {
        self.channel_plugins.lock().len()
            + self.tool_plugins.lock().len()
            + self.webhook_plugins.lock().len()
            + self.service_plugins.lock().len()
            + self.hook_plugins.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plugin_error_display() {
        let err = PluginError {
            code: "INVALID_INPUT".to_string(),
            message: "Missing required field".to_string(),
            retryable: false,
        };
        assert_eq!(err.to_string(), "[INVALID_INPUT] Missing required field");
    }

    #[test]
    fn test_delivery_result() {
        let result = DeliveryResult {
            ok: true,
            message_id: Some("msg-123".to_string()),
            error: None,
            retryable: false,
            conversation_id: None,
            to_jid: None,
            poll_id: None,
        };
        assert!(result.ok);
        assert_eq!(result.message_id, Some("msg-123".to_string()));
    }

    #[test]
    fn test_delivery_result_with_optional_fields() {
        let result = DeliveryResult {
            ok: true,
            message_id: Some("msg-456".to_string()),
            error: None,
            retryable: false,
            conversation_id: Some("conv-789".to_string()),
            to_jid: Some("user@example.com".to_string()),
            poll_id: Some("poll-001".to_string()),
        };
        assert!(result.ok);
        assert_eq!(result.conversation_id, Some("conv-789".to_string()));
        assert_eq!(result.to_jid, Some("user@example.com".to_string()));
        assert_eq!(result.poll_id, Some("poll-001".to_string()));
    }

    #[test]
    fn test_plugin_registry() {
        let registry = PluginRegistry::new();
        assert_eq!(registry.count(), 0);
    }

    #[test]
    fn test_chat_type() {
        assert_ne!(ChatType::Dm, ChatType::Group);
        assert_ne!(ChatType::Channel, ChatType::Thread);
    }

    #[test]
    fn test_channel_capabilities_default() {
        let caps = ChannelCapabilities::default();
        assert!(!caps.polls);
        assert!(!caps.reactions);
        assert!(!caps.edit);
    }

    #[test]
    fn test_tool_definition() {
        let def = ToolDefinition {
            name: "search".to_string(),
            description: "Search the web".to_string(),
            input_schema: r#"{"type": "object"}"#.to_string(),
        };
        assert_eq!(def.name, "search");
    }

    #[test]
    fn test_hook_result() {
        let result = HookResult {
            handled: true,
            cancel: false,
            modified_payload: None,
        };
        assert!(result.handled);
        assert!(!result.cancel);
    }
}
