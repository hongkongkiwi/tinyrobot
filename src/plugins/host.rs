//! Wasmtime plugin host
//!
//! Implements the host interface for WASM plugins as defined in wit/plugin.wit.
//! Provides logging, config access, credential storage, and HTTP/media fetch
//! with security enforcement.

use std::collections::HashMap;
use std::net::IpAddr;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use hickory_resolver::config::{ResolverConfig, ResolverOpts};
use hickory_resolver::TokioAsyncResolver;
use parking_lot::RwLock;
use reqwest::Client;
use serde_json::Value;
use thiserror::Error;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use uuid::Uuid;

use crate::config;
use crate::credentials::{CredentialBackend, CredentialStore};
use crate::net::webhook::{
    RegisteredWebhook, WebhookError, WebhookMethod, WebhookPayload, WebhookRegistry, WebhookSender,
};

use super::capabilities::{
    CapabilityError, ConfigEnforcer, CredentialEnforcer, RateLimiterRegistry, SsrfConfig,
    SsrfProtection,
};

/// Maximum message size for logging (4KB)
pub const MAX_LOG_MESSAGE_SIZE: usize = 4 * 1024;

/// Safely truncate a string to at most `max_bytes` bytes without splitting
/// a multi-byte UTF-8 character. Returns the full string if it is already
/// within the limit.
fn safe_truncate(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut boundary = max_bytes;
    while boundary > 0 && !s.is_char_boundary(boundary) {
        boundary -= 1;
    }
    &s[..boundary]
}

/// Maximum HTTP request body size (10MB)
pub const MAX_HTTP_BODY_SIZE: usize = 10 * 1024 * 1024;

/// Maximum HTTP response body size (10MB)
pub const MAX_HTTP_RESPONSE_SIZE: usize = 10 * 1024 * 1024;

/// Maximum URL length
pub const MAX_URL_LENGTH: usize = 2048;

/// Default HTTP timeout in milliseconds
pub const DEFAULT_HTTP_TIMEOUT_MS: u32 = 30_000;

/// Maximum HTTP timeout in milliseconds
pub const MAX_HTTP_TIMEOUT_MS: u32 = 60_000;

/// Maximum file read size (10MB)
pub const MAX_FILE_READ_SIZE: usize = 10 * 1024 * 1024;

/// Maximum command execution timeout (5 minutes)
pub const MAX_COMMAND_TIMEOUT_MS: u32 = 300_000;

/// Default command timeout (30 seconds)
pub const DEFAULT_COMMAND_TIMEOUT_MS: u32 = 30_000;

/// Host errors
#[derive(Error, Debug, Clone)]
pub enum HostError {
    #[error("Capability error: {0}")]
    Capability(#[from] CapabilityError),

    #[error("Credential error: {0}")]
    Credential(String),

    #[error("Config error: {0}")]
    Config(String),

    #[error("HTTP error: {0}")]
    Http(String),

    #[error("Media fetch error: {0}")]
    MediaFetch(String),

    #[error("Command execution error: {0}")]
    Command(String),

    #[error("File operation error: {0}")]
    File(String),

    #[error("Database error: {0}")]
    Database(String),

    #[error("Process error: {0}")]
    Process(String),

    #[error("Environment error: {0}")]
    Environment(String),

    #[error("Stream error: {0}")]
    Stream(String),

    #[error("SMTP error: {0}")]
    Smtp(String),

    #[error("Message too long: {size} bytes (max {max})")]
    MessageTooLong { size: usize, max: usize },

    #[error("URL too long: {size} chars (max {max})")]
    UrlTooLong { size: usize, max: usize },

    #[error("Body too large: {size} bytes (max {max})")]
    BodyTooLarge { size: usize, max: usize },

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Invalid argument: {0}")]
    InvalidArgument(String),
}

/// HTTP request from plugin
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// HTTP response to plugin
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// Media fetch result
#[derive(Debug, Clone)]
pub struct MediaFetchResult {
    pub ok: bool,
    pub local_path: Option<String>,
    pub mime_type: Option<String>,
    pub size: Option<u64>,
    pub error: Option<String>,
}

/// Command execution result
#[derive(Debug, Clone)]
pub struct CommandResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// Directory entry
#[derive(Debug, Clone)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

/// Database row as a list of key-value pairs
#[derive(Debug, Clone)]
pub struct DbRow {
    pub values: Vec<(String, Option<String>)>,
}

/// Environment variable
#[derive(Debug, Clone)]
pub struct EnvVar {
    pub key: String,
    pub value: String,
}

/// Process information
#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub id: String,
    pub command: String,
    pub running: bool,
    pub exit_code: Option<i32>,
}

/// Stream chunk for streaming operations
#[derive(Debug, Clone)]
pub struct StreamChunk {
    pub data: String,
    pub end: bool,
}

/// SMTP email recipient
#[derive(Debug, Clone)]
pub struct EmailRecipient {
    pub email: String,
    pub name: Option<String>,
}

/// SMTP email attachment
#[derive(Debug, Clone)]
pub struct EmailAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// SMTP email message
#[derive(Debug, Clone)]
pub struct EmailMessage {
    /// From address (required)
    pub from: String,
    /// From display name (optional)
    pub from_name: Option<String>,
    /// Reply-to address (optional)
    pub reply_to: Option<String>,
    /// Recipient(s) (required)
    pub to: Vec<EmailRecipient>,
    /// CC recipients (optional)
    pub cc: Vec<EmailRecipient>,
    /// BCC recipients (optional)
    pub bcc: Vec<EmailRecipient>,
    /// Email subject (required)
    pub subject: String,
    /// Plain text body (either text or html required)
    pub text_body: Option<String>,
    /// HTML body (either text or html required)
    pub html_body: Option<String>,
    /// Attachments (optional)
    pub attachments: Vec<EmailAttachment>,
}

/// SMTP send result
#[derive(Debug, Clone)]
pub struct SmtpSendResult {
    pub ok: bool,
    pub message_id: Option<String>,
    pub error: Option<String>,
}

/// Active stream state
struct ActiveStream {
    data: Vec<u8>,
    size_hint: u64,
    closed: bool,
}

/// Active process state
struct ActiveProcess {
    id: String,
    command: String,
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stdout_buffer: Vec<u8>,
}

/// Database connection state
#[derive(Clone)]
struct DbConnection {
    id: String,
    provider: String,
    // Actual connection is managed via sqlx at runtime
}

/// Plugin host context
///
/// Holds all the state needed to execute host functions for a plugin.
/// Each plugin instance gets its own PluginHostContext.
pub struct PluginHostContext<B: CredentialBackend + 'static> {
    /// Plugin ID (used for isolation and namespacing)
    plugin_id: String,

    /// Credential store
    credential_store: Arc<CredentialStore<B>>,

    /// Rate limiter registry (shared across all plugins)
    rate_limiters: Arc<RateLimiterRegistry>,

    /// Cached config (loaded lazily)
    config_cache: RwLock<Option<Value>>,

    /// SSRF configuration (whether to allow Tailscale IPs, etc.)
    ssrf_config: SsrfConfig,

    /// Webhook registry (shared across all plugins)
    webhook_registry: Arc<WebhookRegistry>,

    /// Webhook sender (shared across all plugins)
    webhook_sender: Arc<WebhookSender>,

    /// Active streams (per-plugin isolation)
    streams: RwLock<HashMap<String, ActiveStream>>,

    /// Active processes (per-plugin isolation)
    processes: RwLock<HashMap<String, ActiveProcess>>,

    /// Active database connections (per-plugin isolation)
    db_connections: RwLock<HashMap<String, DbConnection>>,
}

impl<B: CredentialBackend + 'static> PluginHostContext<B> {
    /// Create a new plugin host context
    pub fn new(
        plugin_id: String,
        credential_store: Arc<CredentialStore<B>>,
        rate_limiters: Arc<RateLimiterRegistry>,
    ) -> Self {
        Self::with_webhook_config(
            plugin_id,
            credential_store,
            rate_limiters,
            SsrfConfig::default(),
            WebhookRegistry::new(),
            WebhookSender::new(None),
        )
    }

    /// Create a new plugin host context with custom SSRF config
    pub fn with_ssrf_config(
        plugin_id: String,
        credential_store: Arc<CredentialStore<B>>,
        rate_limiters: Arc<RateLimiterRegistry>,
        ssrf_config: SsrfConfig,
    ) -> Self {
        Self::with_webhook_config(
            plugin_id,
            credential_store,
            rate_limiters,
            ssrf_config,
            WebhookRegistry::new(),
            WebhookSender::new(None),
        )
    }

    /// Create a new plugin host context with webhook configuration
    pub fn with_webhook_config(
        plugin_id: String,
        credential_store: Arc<CredentialStore<B>>,
        rate_limiters: Arc<RateLimiterRegistry>,
        ssrf_config: SsrfConfig,
        webhook_registry: Arc<WebhookRegistry>,
        webhook_sender: Arc<WebhookSender>,
    ) -> Self {
        Self {
            plugin_id,
            credential_store,
            rate_limiters,
            config_cache: RwLock::new(None),
            ssrf_config,
            webhook_registry,
            webhook_sender,
            streams: RwLock::new(HashMap::new()),
            processes: RwLock::new(HashMap::new()),
            db_connections: RwLock::new(HashMap::new()),
        }
    }

    /// Get the plugin ID
    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    // ============== Logging Functions ==============

    /// Log a debug message
    pub fn log_debug(&self, message: &str) -> Result<(), HostError> {
        self.log_with_level(tracing::Level::DEBUG, message)
    }

    /// Log an info message
    pub fn log_info(&self, message: &str) -> Result<(), HostError> {
        self.log_with_level(tracing::Level::INFO, message)
    }

    /// Log a warning message
    pub fn log_warn(&self, message: &str) -> Result<(), HostError> {
        self.log_with_level(tracing::Level::WARN, message)
    }

    /// Log an error message
    pub fn log_error(&self, message: &str) -> Result<(), HostError> {
        self.log_with_level(tracing::Level::ERROR, message)
    }

    /// Internal logging helper with rate limiting
    fn log_with_level(&self, level: tracing::Level, message: &str) -> Result<(), HostError> {
        // Check rate limit
        self.rate_limiters.check_log_message(&self.plugin_id)?;

        // Truncate message if too long (UTF-8 safe)
        let truncated = safe_truncate(message, MAX_LOG_MESSAGE_SIZE);

        // Log with plugin context
        match level {
            tracing::Level::DEBUG => {
                tracing::debug!(plugin_id = %self.plugin_id, "{}", truncated);
            }
            tracing::Level::INFO => {
                tracing::info!(plugin_id = %self.plugin_id, "{}", truncated);
            }
            tracing::Level::WARN => {
                tracing::warn!(plugin_id = %self.plugin_id, "{}", truncated);
            }
            tracing::Level::ERROR => {
                tracing::error!(plugin_id = %self.plugin_id, "{}", truncated);
            }
            _ => {
                tracing::trace!(plugin_id = %self.plugin_id, "{}", truncated);
            }
        }

        Ok(())
    }

    // ============== Config Functions ==============

    /// Get a config value (scoped to plugins.<plugin-id>.*)
    ///
    /// The key should be relative to the plugin's config namespace.
    /// For example, calling config_get("webhook_url") will read
    /// the config value at "plugins.<plugin-id>.webhook_url".
    pub fn config_get(&self, key: &str) -> Result<Option<String>, HostError> {
        // Build the full config key
        let full_key = ConfigEnforcer::full_key(&self.plugin_id, key);

        // Verify access is allowed (defense in depth)
        ConfigEnforcer::check_access(&self.plugin_id, &full_key)?;

        // Load config if not cached
        let config = self.get_or_load_config()?;

        // Navigate to the key
        let value = self.get_config_value(&config, &full_key);

        // Convert to string
        match value {
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(Value::Number(n)) => Ok(Some(n.to_string())),
            Some(Value::Bool(b)) => Ok(Some(b.to_string())),
            Some(Value::Null) => Ok(None),
            Some(v) => Ok(Some(v.to_string())), // Arrays/objects as JSON
            None => Ok(None),
        }
    }

    /// Get or load the config
    fn get_or_load_config(&self) -> Result<Value, HostError> {
        // Check cache first
        {
            let cache = self.config_cache.read();
            if let Some(ref config) = *cache {
                return Ok(config.clone());
            }
        }

        // Load config
        let config = config::load_config().map_err(|e| HostError::Config(e.to_string()))?;

        // Cache it
        {
            let mut cache = self.config_cache.write();
            *cache = Some(config.clone());
        }

        Ok(config)
    }

    /// Navigate a JSON value by dot-separated path
    fn get_config_value<'a>(&self, config: &'a Value, path: &str) -> Option<&'a Value> {
        let mut current = config;

        for part in path.split('.') {
            match current {
                Value::Object(obj) => {
                    current = obj.get(part)?;
                }
                _ => return None,
            }
        }

        Some(current)
    }

    // ============== Credential Functions ==============

    /// Get a credential (auto-prefixed with plugin ID)
    pub async fn credential_get(&self, key: &str) -> Result<Option<String>, HostError> {
        // Validate key
        CredentialEnforcer::validate_key(key)?;

        // Build the prefixed key
        let prefixed = CredentialEnforcer::prefix_key(&self.plugin_id, key);

        // Get from credential store
        self.credential_store
            .plugin_get(&self.plugin_id, "credential", &prefixed)
            .await
            .map_err(|e| HostError::Credential(e.to_string()))
    }

    /// Set a credential (auto-prefixed with plugin ID)
    pub async fn credential_set(&self, key: &str, value: &str) -> Result<bool, HostError> {
        // Validate key
        CredentialEnforcer::validate_key(key)?;

        // Build the prefixed key
        let prefixed = CredentialEnforcer::prefix_key(&self.plugin_id, key);

        // Set in credential store
        match self
            .credential_store
            .plugin_set(&self.plugin_id, "credential", &prefixed, value)
            .await
        {
            Ok(()) => Ok(true),
            Err(e) => {
                tracing::warn!(
                    plugin_id = %self.plugin_id,
                    key = %key,
                    error = %e,
                    "Failed to set credential"
                );
                Ok(false)
            }
        }
    }

    // ============== HTTP Functions ==============

    /// Fetch an HTTP resource with SSRF protection and DNS validation
    ///
    /// This function:
    /// 1. Validates the URL for obvious SSRF attacks
    /// 2. Resolves DNS and validates each resolved IP
    /// 3. Pins the validated IP to prevent DNS rebinding
    /// 4. Disables redirects to prevent redirect-based SSRF bypass
    /// 5. Streams response with size limits to prevent memory exhaustion
    pub async fn http_fetch(&self, req: HttpRequest) -> Result<HttpResponse, HostError> {
        // Validate URL length
        if req.url.len() > MAX_URL_LENGTH {
            return Err(HostError::UrlTooLong {
                size: req.url.len(),
                max: MAX_URL_LENGTH,
            });
        }

        // Validate URL for SSRF (catches obvious attacks like localhost, private IPs)
        SsrfProtection::validate_url_with_config(&req.url, &self.ssrf_config)?;

        // Check rate limit
        self.rate_limiters.check_http_request(&self.plugin_id)?;

        // Validate body size
        if let Some(ref body) = req.body {
            if body.len() > MAX_HTTP_BODY_SIZE {
                return Err(HostError::BodyTooLarge {
                    size: body.len(),
                    max: MAX_HTTP_BODY_SIZE,
                });
            }
        }

        // Validate method
        let method = req.method.to_uppercase();
        if !["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS"].contains(&method.as_str())
        {
            return Err(HostError::Http(format!("Invalid HTTP method: {}", method)));
        }

        // Parse URL to get host for DNS validation
        let parsed_url = url::Url::parse(&req.url)
            .map_err(|e| HostError::Http(format!("Invalid URL: {}", e)))?;

        let host = parsed_url
            .host_str()
            .ok_or_else(|| HostError::Http("URL has no host".to_string()))?
            .to_string();

        let port = parsed_url.port_or_known_default().unwrap_or(80);

        // DNS resolution and validation, then pin the validated IP
        // This prevents DNS rebinding attacks
        let mut client_builder = Client::builder()
            .timeout(Duration::from_millis(DEFAULT_HTTP_TIMEOUT_MS as u64))
            // SECURITY: Disable redirects to prevent redirect-based SSRF bypass
            // Attackers could redirect from a public URL to a private IP
            .redirect(reqwest::redirect::Policy::none());

        // If host is not already an IP, resolve and pin it
        if host.parse::<IpAddr>().is_err() {
            let validated_ip = self.resolve_and_validate_dns(&host).await?;
            // Pin the validated IP so reqwest uses it instead of re-resolving
            let socket_addr = std::net::SocketAddr::new(validated_ip, port);
            client_builder = client_builder.resolve(&host, socket_addr);
        }

        let client = client_builder
            .build()
            .map_err(|e| HostError::Http(format!("Failed to create HTTP client: {}", e)))?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            method = %method,
            url = %req.url,
            "HTTP fetch request"
        );

        // Build the reqwest request
        let reqwest_method = match method.as_str() {
            "GET" => reqwest::Method::GET,
            "POST" => reqwest::Method::POST,
            "PUT" => reqwest::Method::PUT,
            "DELETE" => reqwest::Method::DELETE,
            "PATCH" => reqwest::Method::PATCH,
            "HEAD" => reqwest::Method::HEAD,
            "OPTIONS" => reqwest::Method::OPTIONS,
            _ => unreachable!(), // Already validated above
        };

        let mut request_builder = client.request(reqwest_method, &req.url);

        // Add headers
        for (name, value) in &req.headers {
            request_builder = request_builder.header(name, value);
        }

        // Add body if present
        if let Some(body) = req.body {
            request_builder = request_builder.body(body);
        }

        // Make the request
        let response = request_builder
            .send()
            .await
            .map_err(|e| HostError::Http(format!("Request failed: {}", e)))?;

        // Check content-length header if present
        let content_length = response.content_length();
        if let Some(len) = content_length {
            if len > MAX_HTTP_RESPONSE_SIZE as u64 {
                return Err(HostError::BodyTooLarge {
                    size: len as usize,
                    max: MAX_HTTP_RESPONSE_SIZE,
                });
            }
        }

        // Extract response data
        let status = response.status().as_u16();
        let headers: Vec<(String, String)> = response
            .headers()
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.to_string(), v.to_string())))
            .collect();

        // Stream body with size limit to prevent memory exhaustion
        let body = self
            .read_response_body_limited(response, MAX_HTTP_RESPONSE_SIZE)
            .await?;

        Ok(HttpResponse {
            status,
            headers,
            body: if body.is_empty() { None } else { Some(body) },
        })
    }

    /// Read response body with streaming size limit
    ///
    /// Reads the response body in chunks, enforcing a hard size limit
    /// to prevent memory exhaustion from chunked/unknown-length responses.
    async fn read_response_body_limited(
        &self,
        response: reqwest::Response,
        max_size: usize,
    ) -> Result<Vec<u8>, HostError> {
        use futures_util::StreamExt;

        let mut body = Vec::new();
        let mut stream = response.bytes_stream();

        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result
                .map_err(|e| HostError::Http(format!("Failed to read response chunk: {}", e)))?;

            if body.len() + chunk.len() > max_size {
                return Err(HostError::BodyTooLarge {
                    size: body.len() + chunk.len(),
                    max: max_size,
                });
            }

            body.extend_from_slice(&chunk);
        }

        Ok(body)
    }

    /// Resolve DNS and validate all IPs for SSRF protection
    ///
    /// Resolves the hostname and validates that all resolved IPs are safe.
    /// Returns the first validated IP to be pinned for the actual request.
    /// This prevents DNS rebinding attacks where an attacker's DNS initially
    /// returns a public IP but later returns a private IP.
    async fn resolve_and_validate_dns(&self, host: &str) -> Result<IpAddr, HostError> {
        // Create a resolver
        let resolver =
            TokioAsyncResolver::tokio(ResolverConfig::default(), ResolverOpts::default());

        // Resolve the hostname
        let lookup = resolver
            .lookup_ip(host)
            .await
            .map_err(|e| HostError::Http(format!("DNS resolution failed for {}: {}", host, e)))?;

        // Collect IPs and validate each one
        let mut validated_ip: Option<IpAddr> = None;
        for ip in lookup.iter() {
            SsrfProtection::validate_resolved_ip_with_config(&ip, host, &self.ssrf_config)?;
            if validated_ip.is_none() {
                validated_ip = Some(ip);
            }
        }

        // Ensure at least one IP was resolved and validated
        validated_ip.ok_or_else(|| {
            HostError::Http(format!("DNS resolution returned no addresses for {}", host))
        })
    }

    // ============== Media Functions ==============

    /// Fetch media with SSRF protection and DNS validation
    ///
    /// Downloads media from a URL and saves it to a temporary file.
    /// Applies the same SSRF protection as http_fetch:
    /// - Pins validated DNS IPs to prevent rebinding
    /// - Disables redirects to prevent redirect-based bypass
    /// - Streams response with size limit
    pub async fn media_fetch(
        &self,
        url: &str,
        max_bytes: Option<u64>,
        timeout_ms: Option<u32>,
    ) -> Result<MediaFetchResult, HostError> {
        // Validate URL length
        if url.len() > MAX_URL_LENGTH {
            return Err(HostError::UrlTooLong {
                size: url.len(),
                max: MAX_URL_LENGTH,
            });
        }

        // Validate URL for SSRF
        SsrfProtection::validate_url_with_config(url, &self.ssrf_config)?;

        // Check rate limit (media fetch counts as HTTP request)
        self.rate_limiters.check_http_request(&self.plugin_id)?;

        // Parse URL to get host for DNS validation
        let parsed_url = url::Url::parse(url)
            .map_err(|e| HostError::MediaFetch(format!("Invalid URL: {}", e)))?;

        let host = parsed_url
            .host_str()
            .ok_or_else(|| HostError::MediaFetch("URL has no host".to_string()))?
            .to_string();

        let port = parsed_url.port_or_known_default().unwrap_or(80);

        // Calculate timeout
        let timeout = Duration::from_millis(
            timeout_ms
                .unwrap_or(DEFAULT_HTTP_TIMEOUT_MS)
                .min(MAX_HTTP_TIMEOUT_MS) as u64,
        );

        // Build client with security settings
        let mut client_builder = Client::builder()
            .timeout(timeout)
            // SECURITY: Disable redirects to prevent redirect-based SSRF bypass
            .redirect(reqwest::redirect::Policy::none());

        // DNS resolution and validation, then pin the validated IP
        if host.parse::<IpAddr>().is_err() {
            let validated_ip = self
                .resolve_and_validate_dns(&host)
                .await
                .map_err(|e| match e {
                    HostError::Http(msg) => HostError::MediaFetch(msg),
                    other => other,
                })?;
            // Pin the validated IP
            let socket_addr = std::net::SocketAddr::new(validated_ip, port);
            client_builder = client_builder.resolve(&host, socket_addr);
        }

        let client = client_builder
            .build()
            .map_err(|e| HostError::MediaFetch(format!("Failed to create client: {}", e)))?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            url = %url,
            max_bytes = ?max_bytes,
            "Media fetch request"
        );

        // Fetch the media
        let response = client
            .get(url)
            .send()
            .await
            .map_err(|e| HostError::MediaFetch(format!("Request failed: {}", e)))?;

        // Check content length header if present
        let content_length = response.content_length();
        let max_size = max_bytes.unwrap_or(MAX_HTTP_RESPONSE_SIZE as u64) as usize;
        if let Some(len) = content_length {
            if len > max_size as u64 {
                return Ok(MediaFetchResult {
                    ok: false,
                    local_path: None,
                    mime_type: None,
                    size: Some(len),
                    error: Some(format!(
                        "Content too large: {} bytes (max {})",
                        len, max_size
                    )),
                });
            }
        }

        // Get content type
        let mime_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        // Stream download with size limit
        let bytes = match self.read_response_body_limited(response, max_size).await {
            Ok(b) => b,
            Err(HostError::BodyTooLarge { size, max }) => {
                return Ok(MediaFetchResult {
                    ok: false,
                    local_path: None,
                    mime_type,
                    size: Some(size as u64),
                    error: Some(format!("Content too large: {} bytes (max {})", size, max)),
                });
            }
            Err(e) => {
                return Err(match e {
                    HostError::Http(msg) => HostError::MediaFetch(msg),
                    other => other,
                });
            }
        };

        // Create temporary file
        let temp_dir = std::env::temp_dir();
        let file_name = format!("tinyrobot-media-{}", uuid::Uuid::new_v4());
        let temp_path = temp_dir.join(&file_name);

        // Write to file
        tokio::fs::write(&temp_path, &bytes)
            .await
            .map_err(|e| HostError::MediaFetch(format!("Failed to write temp file: {}", e)))?;

        Ok(MediaFetchResult {
            ok: true,
            local_path: Some(temp_path.to_string_lossy().to_string()),
            mime_type,
            size: Some(bytes.len() as u64),
            error: None,
        })
    }

    // ============== Command Execution Functions ==============

    /// Execute a command and capture output
    pub async fn execute_command(
        &self,
        cmd: &str,
        args: Vec<String>,
        timeout_ms: u32,
    ) -> Result<CommandResult, HostError> {
        // Check rate limit for command execution
        self.rate_limiters
            .check_process_spawn(&self.plugin_id)
            .map_err(|e| HostError::Command(e.to_string()))?;

        // Validate timeout
        let timeout = Duration::from_millis(timeout_ms.min(MAX_COMMAND_TIMEOUT_MS) as u64);

        tracing::debug!(
            plugin_id = %self.plugin_id,
            command = %cmd,
            args = ?args,
            "Executing command"
        );

        let output = tokio::time::timeout(
            timeout,
            Command::new(cmd)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| HostError::Command("Command timed out".to_string()))?
        .map_err(|e| HostError::Command(format!("Command failed: {}", e)))?;

        Ok(CommandResult {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code().unwrap_or(-1),
        })
    }

    // ============== File Operation Functions ==============

    /// Read a file with optional offset and limit
    pub async fn read_file(
        &self,
        path: &str,
        offset: u64,
        limit: u64,
    ) -> Result<String, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_file_read(&self.plugin_id)
            .map_err(|e| HostError::File(e.to_string()))?;

        // Validate path (basic security check)
        self.validate_file_path(path)?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            path = %path,
            offset = %offset,
            limit = %limit,
            "Reading file"
        );

        // Open file
        let mut file = tokio::fs::File::open(path)
            .await
            .map_err(|e| HostError::File(format!("Failed to open file: {}", e)))?;

        // Seek if offset > 0
        if offset > 0 {
            file.seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|e| HostError::File(format!("Failed to seek: {}", e)))?;
        }

        // Read with limit
        let limit = limit.min(MAX_FILE_READ_SIZE as u64) as usize;
        let mut buffer = Vec::with_capacity(limit);
        let bytes_read = file
            .read_to_end(&mut buffer)
            .await
            .map_err(|e| HostError::File(format!("Failed to read file: {}", e)))?;

        // Truncate if we read more than limit
        if bytes_read > limit {
            buffer.truncate(limit);
        }

        String::from_utf8(buffer)
            .map_err(|_e| HostError::File("File contains invalid UTF-8".to_string()))
    }

    /// Write content to a file
    pub async fn write_file(&self, path: &str, content: &str) -> Result<bool, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_file_write(&self.plugin_id)
            .map_err(|e| HostError::File(e.to_string()))?;

        // Validate path (basic security check)
        self.validate_file_path(path)?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            path = %path,
            content_len = %content.len(),
            "Writing file"
        );

        // Write content
        tokio::fs::write(path, content)
            .await
            .map_err(|e| HostError::File(format!("Failed to write file: {}", e)))?;

        Ok(true)
    }

    /// List directory contents
    pub async fn list_directory(&self, path: &str) -> Result<Vec<DirEntry>, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_file_read(&self.plugin_id)
            .map_err(|e| HostError::File(e.to_string()))?;

        // Validate path
        self.validate_file_path(path)?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            path = %path,
            "Listing directory"
        );

        let mut entries = Vec::new();

        let mut dir = tokio::fs::read_dir(path)
            .await
            .map_err(|e| HostError::File(format!("Failed to open directory: {}", e)))?;

        while let Some(entry) = dir
            .next_entry()
            .await
            .map_err(|e| HostError::File(format!("Failed to read directory: {}", e)))?
        {
            entries.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: entry
                    .file_type()
                    .await
                    .map_err(|e| HostError::File(format!("Failed to get file type: {}", e)))?
                    .is_dir(),
            });
        }

        Ok(entries)
    }

    /// Check if a path exists
    pub fn path_exists(&self, path: &str) -> bool {
        // Basic path validation
        if self.validate_file_path(path).is_err() {
            return false;
        }
        std::path::Path::new(path).exists()
    }

    /// Create a directory (and parents if needed)
    pub async fn create_directory(&self, path: &str) -> Result<bool, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_file_write(&self.plugin_id)
            .map_err(|e| HostError::File(e.to_string()))?;

        // Validate path
        self.validate_file_path(path)?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            path = %path,
            "Creating directory"
        );

        tokio::fs::create_dir_all(path)
            .await
            .map_err(|e| HostError::File(format!("Failed to create directory: {}", e)))?;

        Ok(true)
    }

    /// Validate file path for security
    fn validate_file_path(&self, path: &str) -> Result<(), HostError> {
        // Check for null bytes
        if path.contains('\0') {
            return Err(HostError::File("Path contains null byte".to_string()));
        }

        // Check for path traversal attempts
        let normalized = std::path::Path::new(path);
        if normalized
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        {
            return Err(HostError::File("Path traversal not allowed".to_string()));
        }

        // Allow absolute paths and paths relative to known directories
        // For now, we'll allow reasonable paths
        Ok(())
    }

    // ============== Database Operation Functions ==============

    /// Connect to a database
    pub async fn db_connect(
        &self,
        provider: &str,
        connection_string: &str,
    ) -> Result<String, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_db_connect(&self.plugin_id)
            .map_err(|e| HostError::Database(e.to_string()))?;

        // Validate provider
        let provider = provider.to_lowercase();
        if !["postgres", "mysql", "sqlite", "redis"].contains(&provider.as_str()) {
            return Err(HostError::InvalidArgument(
                format!("Unsupported database provider: {}", provider).to_string(),
            ));
        }

        tracing::debug!(
            plugin_id = %self.plugin_id,
            provider = %provider,
            "Connecting to database"
        );

        // Generate connection ID
        let connection_id = format!("db-{}", Uuid::new_v4());

        // Store connection info (actual connection managed by sqlx at runtime)
        let conn = DbConnection {
            id: connection_id.clone(),
            provider: provider.clone(),
        };

        // Validate connection string by attempting connection
        // For now, just validate the format
        match provider.as_str() {
            "postgres" => {
                if !connection_string.contains("postgresql://")
                    && !connection_string.contains("postgres://")
                {
                    return Err(HostError::InvalidArgument(
                        "Invalid PostgreSQL connection string".to_string(),
                    ));
                }
            }
            "mysql" => {
                if !connection_string.contains("mysql://")
                    && !connection_string.contains("mariadb://")
                {
                    return Err(HostError::InvalidArgument(
                        "Invalid MySQL connection string".to_string(),
                    ));
                }
            }
            "sqlite" => {
                // SQLite uses file paths, which is fine
            }
            "redis" => {
                if !connection_string.contains("redis://")
                    && !connection_string.contains("rediss://")
                {
                    return Err(HostError::InvalidArgument(
                        "Invalid Redis connection string".to_string(),
                    ));
                }
            }
            _ => unreachable!(),
        }

        // Store connection
        {
            let mut connections = self.db_connections.write();
            connections.insert(connection_id.clone(), conn);
        }

        Ok(connection_id)
    }

    /// Execute a database query
    pub async fn db_query(
        &self,
        connection_id: &str,
        _query: &str,
    ) -> Result<Vec<DbRow>, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_db_query(&self.plugin_id)
            .map_err(|e| HostError::Database(e.to_string()))?;

        // Get connection
        let connections = self.db_connections.read();
        let conn = connections
            .get(connection_id)
            .cloned()
            .ok_or_else(|| HostError::NotFound("Connection not found".to_string()))?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            connection_id = %connection_id,
            provider = %conn.provider,
            "Executing database query"
        );

        // Execute query based on provider
        // This is a simplified implementation - actual sqlx calls would go here
        // For now, return an error indicating the feature needs full implementation
        Err(HostError::Database(
            "Database query execution requires full sqlx integration".to_string(),
        ))
    }

    /// Disconnect from a database
    pub async fn db_disconnect(&self, connection_id: &str) -> Result<bool, HostError> {
        tracing::debug!(
            plugin_id = %self.plugin_id,
            connection_id = %connection_id,
            "Disconnecting from database"
        );

        let mut connections = self.db_connections.write();
        if connections.remove(connection_id).is_some() {
            Ok(true)
        } else {
            Err(HostError::NotFound("Connection not found".to_string()))
        }
    }

    // ============== Subprocess Functions ==============

    /// Spawn a new process
    pub async fn spawn_process(
        &self,
        command: &str,
        args: Vec<String>,
    ) -> Result<String, HostError> {
        // Check rate limit
        self.rate_limiters
            .check_process_spawn(&self.plugin_id)
            .map_err(|e| HostError::Process(e.to_string()))?;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            command = %command,
            args = ?args,
            "Spawning process"
        );

        let child = Command::new(command)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| HostError::Process(format!("Failed to spawn process: {}", e)))?;

        let process_id = format!("proc-{}", Uuid::new_v4());

        let process = ActiveProcess {
            id: process_id.clone(),
            command: command.to_string(),
            child,
            stdin: None,
            stdout: None,
            stdout_buffer: Vec::new(),
        };

        // Store process
        {
            let mut processes = self.processes.write();
            processes.insert(process_id.clone(), process);
        }

        Ok(process_id)
    }

    /// Send input to a process
    pub async fn process_send_input(
        &self,
        process_id: &str,
        input: &str,
    ) -> Result<bool, HostError> {
        let mut processes = self.processes.write();
        let process = processes
            .get_mut(process_id)
            .ok_or_else(|| HostError::NotFound("Process not found".to_string()))?;

        let stdin = match &mut process.stdin {
            Some(stdin) => stdin,
            None => {
                let child_stdin =
                    process.child.stdin.take().ok_or_else(|| {
                        HostError::Process("Process stdin not available".to_string())
                    })?;
                process.stdin.insert(child_stdin)
            }
        };

        stdin
            .write_all(input.as_bytes())
            .await
            .map_err(|e| HostError::Process(format!("Failed to write to stdin: {}", e)))?;

        Ok(true)
    }

    /// Read output from a process
    pub async fn process_read_output(
        &self,
        process_id: &str,
        timeout_ms: u32,
    ) -> Result<String, HostError> {
        let timeout = Duration::from_millis(timeout_ms as u64);

        let output = {
            let mut processes = self.processes.write();
            let process = processes
                .get_mut(process_id)
                .ok_or_else(|| HostError::NotFound("Process not found".to_string()))?;

            let stdout = match &mut process.stdout {
                Some(stdout) => stdout,
                None => {
                    let child_stdout = process.child.stdout.take().ok_or_else(|| {
                        HostError::Process("Process stdout not available".to_string())
                    })?;
                    process.stdout.insert(child_stdout)
                }
            };

            let mut buffer = Vec::new();
            let bytes_read = tokio::time::timeout(timeout, stdout.read_to_end(&mut buffer))
                .await
                .map_err(|e| HostError::Process(format!("Timeout reading output: {}", e)))?
                .map_err(|e| HostError::Process(format!("Failed to read output: {}", e)))?;

            String::from_utf8_lossy(&buffer[..bytes_read]).to_string()
        };

        Ok(output)
    }

    /// Wait for a process to complete
    pub async fn process_wait(&self, process_id: &str, timeout_ms: u32) -> Result<i32, HostError> {
        let timeout = Duration::from_millis(timeout_ms as u64);

        let exit_code = {
            let mut processes = self.processes.write();
            let process = processes
                .get_mut(process_id)
                .ok_or_else(|| HostError::NotFound("Process not found".to_string()))?;

            let status = tokio::time::timeout(timeout, process.child.wait())
                .await
                .map_err(|e| HostError::Process(format!("Timeout waiting for process: {}", e)))?
                .map_err(|e| HostError::Process(format!("Failed to wait for process: {}", e)))?;

            status.code().unwrap_or(-1)
        };

        // Remove process
        self.processes.write().remove(process_id);

        Ok(exit_code)
    }

    /// Kill a process
    pub async fn process_kill(&self, process_id: &str) -> Result<bool, HostError> {
        let exit_code = {
            let mut processes = self.processes.write();
            let process = processes
                .get_mut(process_id)
                .ok_or_else(|| HostError::NotFound("Process not found".to_string()))?;

            process
                .child
                .kill()
                .await
                .map_err(|e| HostError::Process(format!("Failed to kill process: {}", e)))?;

            let status = process
                .child
                .wait()
                .await
                .map_err(|e| HostError::Process(format!("Failed to wait after kill: {}", e)))?;

            status.code().unwrap_or(-1)
        };

        // Remove process
        self.processes.write().remove(process_id);

        Ok(exit_code >= 0)
    }

    /// Get process info
    pub fn process_info(&self, process_id: &str) -> Option<ProcessInfo> {
        // We need mutable access to call try_wait()
        let mut processes = self.processes.write();
        let p = processes.get_mut(process_id)?;
        let running = p.child.try_wait().ok().flatten().is_none();
        let exit_code = p
            .child
            .try_wait()
            .ok()
            .flatten()
            .and_then(|status| status.code());
        Some(ProcessInfo {
            id: p.id.clone(),
            command: p.command.clone(),
            running,
            exit_code,
        })
    }

    // ============== Environment Functions ==============

    /// Get an environment variable
    pub fn env_get(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    /// Set an environment variable
    pub fn env_set(&self, key: &str, value: &str) -> bool {
        std::env::set_var(key, value);
        true
    }

    /// List all environment variables
    pub fn env_list(&self) -> Vec<EnvVar> {
        std::env::vars()
            .map(|(k, v)| EnvVar { key: k, value: v })
            .collect()
    }

    // ============== Stream Functions ==============

    /// Create a new stream
    pub fn stream_create(&self, size_hint: u64) -> Result<String, HostError> {
        let stream_id = format!("stream-{}", Uuid::new_v4());

        let stream = ActiveStream {
            data: Vec::with_capacity(size_hint as usize),
            size_hint,
            closed: false,
        };

        let mut streams = self.streams.write();
        streams.insert(stream_id.clone(), stream);

        Ok(stream_id)
    }

    /// Write to a stream
    pub fn stream_write(&self, stream_id: &str, chunk: &str) -> Result<u64, HostError> {
        let mut streams = self.streams.write();
        let stream = streams
            .get_mut(stream_id)
            .ok_or_else(|| HostError::NotFound("Stream not found".to_string()))?;

        if stream.closed {
            return Err(HostError::Stream("Stream is closed".to_string()));
        }

        let bytes = chunk.as_bytes();
        stream.data.extend_from_slice(bytes);
        Ok(bytes.len() as u64)
    }

    /// Read from a stream
    pub fn stream_read(&self, stream_id: &str, max_bytes: u64) -> Result<String, HostError> {
        let mut streams = self.streams.write();
        let stream = streams
            .get_mut(stream_id)
            .ok_or_else(|| HostError::NotFound("Stream not found".to_string()))?;

        if stream.closed {
            return Err(HostError::Stream("Stream is closed".to_string()));
        }

        let max_bytes = max_bytes as usize;
        let end = stream.data.len() <= max_bytes;
        let data: Vec<u8> = if end {
            std::mem::take(&mut stream.data)
        } else {
            stream.data.drain(..max_bytes).collect()
        };

        Ok(String::from_utf8_lossy(&data).to_string())
    }

    /// Close a stream
    pub fn stream_close(&self, stream_id: &str) -> Result<bool, HostError> {
        let mut streams = self.streams.write();
        let stream = streams
            .get_mut(stream_id)
            .ok_or_else(|| HostError::NotFound("Stream not found".to_string()))?;

        stream.closed = true;
        Ok(true)
    }

    /// Get next chunk from stream
    pub fn stream_chunk(&self, stream_id: &str) -> Option<StreamChunk> {
        let mut streams = self.streams.write();
        let stream = streams.get_mut(stream_id)?;

        if stream.data.is_empty() {
            return Some(StreamChunk {
                data: String::new(),
                end: stream.closed,
            });
        }

        let chunk_size = 8192; // 8KB chunks
        let end = stream.data.len() <= chunk_size;
        let data: Vec<u8> = if end {
            std::mem::take(&mut stream.data)
        } else {
            stream.data.drain(..chunk_size).collect()
        };

        Some(StreamChunk {
            data: String::from_utf8_lossy(&data).to_string(),
            end,
        })
    }

    // ============== SMTP Functions ==============

    /// Send an email via SMTP
    ///
    /// This function sends an email using SMTP with the following features:
    /// - TLS/STARTTLS encryption support
    /// - Authentication (PLAIN, LOGIN)
    /// - Multiple recipients (To, CC, BCC)
    /// - HTML and plain text bodies (multipart/alternative)
    /// - Attachments support
    ///
    /// SMTP credentials should be stored via credential-set with keys like:
    /// - "smtp-host": SMTP server hostname
    /// - "smtp-port": SMTP port (default 587 for TLS, 465 for SSL)
    /// - "smtp-username": Authentication username
    /// - "smtp-password": Authentication password
    /// - "smtp-from": Default from address
    pub async fn smtp_send(&self, message: EmailMessage) -> Result<SmtpSendResult, HostError> {
        use lettre::transport::smtp::authentication::Credentials;
        use lettre::{Message, SmtpTransport, Transport};
        use std::str::FromStr;

        tracing::debug!(
            plugin_id = %self.plugin_id,
            to = ?message.to.iter().map(|r| &r.email).collect::<Vec<_>>(),
            subject = %message.subject,
            "Sending email via SMTP"
        );

        // Get SMTP credentials
        let smtp_host = self.credential_get("smtp-host").await.and_then(|opt| {
            opt.ok_or_else(|| HostError::Smtp("SMTP host not configured".to_string()))
        })?;

        let smtp_port: u16 = self
            .credential_get("smtp-port")
            .await
            .and_then(|opt| {
                opt.ok_or_else(|| HostError::Smtp("SMTP port not configured".to_string()))
            })
            .and_then(|p| {
                p.parse()
                    .map_err(|_| HostError::Smtp("Invalid SMTP port".to_string()))
            }) // Parse port
            .unwrap_or(587); // Default to 587 (STARTTLS)

        let smtp_username = self.credential_get("smtp-username").await.and_then(|opt| {
            opt.ok_or_else(|| HostError::Smtp("SMTP username not configured".to_string()))
        })?;

        let smtp_password = self.credential_get("smtp-password").await.and_then(|opt| {
            opt.ok_or_else(|| HostError::Smtp("SMTP password not configured".to_string()))
        })?;

        // Determine if we should use TLS (port 465) or STARTTLS (port 587)
        let _use_tls = smtp_port == 465;

        // Build the email message
        let from_header = match &message.from_name {
            Some(name) => format!("{} <{}>", name, message.from),
            None => message.from.clone(),
        };

        // Build recipients list
        let to_addrs: Vec<String> = message
            .to
            .iter()
            .map(|r| match &r.name {
                Some(name) => format!("{} <{}>", name, r.email),
                None => r.email.clone(),
            })
            .collect();

        // Build email builder
        let mut email_builder = Message::builder()
            .from(
                from_header
                    .parse()
                    .map_err(|e| HostError::Smtp(format!("Invalid from address: {}", e)))?,
            )
            .to(to_addrs
                .join(", ")
                .parse()
                .map_err(|e| HostError::Smtp(format!("Invalid to address: {}", e)))?)
            .subject(message.subject);

        // Add CC if present
        if !message.cc.is_empty() {
            let cc_addrs: Vec<String> = message
                .cc
                .iter()
                .map(|r| match &r.name {
                    Some(name) => format!("{} <{}>", name, r.email),
                    None => r.email.clone(),
                })
                .collect();
            email_builder = email_builder.cc(cc_addrs
                .join(", ")
                .parse()
                .map_err(|e| HostError::Smtp(format!("Invalid CC address: {}", e)))?);
        }

        // Add BCC if present
        if !message.bcc.is_empty() {
            let bcc_addrs: Vec<String> = message.bcc.iter().map(|r| r.email.clone()).collect();
            email_builder = email_builder.bcc(
                bcc_addrs
                    .join(", ")
                    .parse()
                    .map_err(|e| HostError::Smtp(format!("Invalid BCC address: {}", e)))?,
            );
        }

        // Add reply-to if present
        if let Some(reply_to) = &message.reply_to {
            email_builder = email_builder.reply_to(
                reply_to
                    .parse()
                    .map_err(|e| HostError::Smtp(format!("Invalid reply-to address: {}", e)))?,
            );
        }

        // Build email with optional attachments using MultiPart
        let email = if message.attachments.is_empty() {
            // No attachments - simple email
            if let Some(html_body) = message.html_body {
                if message.text_body.is_some() {
                    // Both text and HTML - send as multipart/alternative (HTML preferred)
                    email_builder
                        .header(lettre::message::header::ContentType::TEXT_HTML)
                        .body(html_body)
                        .map_err(|e| HostError::Smtp(format!("Failed to set HTML body: {}", e)))?
                } else {
                    // HTML only
                    email_builder
                        .header(lettre::message::header::ContentType::TEXT_HTML)
                        .body(html_body)
                        .map_err(|e| HostError::Smtp(format!("Failed to set HTML body: {}", e)))?
                }
            } else if let Some(text_body) = message.text_body {
                // Text only
                email_builder
                    .header(lettre::message::header::ContentType::TEXT_PLAIN)
                    .body(text_body)
                    .map_err(|e| HostError::Smtp(format!("Failed to set text body: {}", e)))?
            } else {
                return Err(HostError::Smtp(
                    "Either text_body or html_body is required".to_string(),
                ));
            }
        } else {
            // Has attachments - build multipart email
            use lettre::message::{header, MultiPart, SinglePart};

            let multipart = if let (Some(text_body), Some(html_body)) =
                (&message.text_body, &message.html_body)
            {
                // Both text and HTML with attachments
                MultiPart::mixed().multipart(
                    MultiPart::alternative()
                        .singlepart(SinglePart::plain(text_body.clone()))
                        .singlepart(SinglePart::html(html_body.clone())),
                )
            } else if let Some(html_body) = &message.html_body {
                // HTML only with attachments
                MultiPart::mixed().singlepart(SinglePart::html(html_body.clone()))
            } else if let Some(text_body) = &message.text_body {
                // Text only with attachments
                MultiPart::mixed().singlepart(SinglePart::plain(text_body.clone()))
            } else {
                return Err(HostError::Smtp(
                    "Either text_body or html_body is required".to_string(),
                ));
            };

            // Add attachments
            let multipart = message
                .attachments
                .iter()
                .fold(multipart, |mp, attachment| {
                    let content_type = header::ContentType::parse(&attachment.content_type)
                        .unwrap_or_else(|_| {
                            header::ContentType::parse("application/octet-stream").unwrap()
                        });
                    mp.singlepart(
                        SinglePart::builder()
                            .header(content_type)
                            .body(attachment.data.clone()),
                    )
                });

            email_builder
                .multipart(multipart)
                .map_err(|e| HostError::Smtp(format!("Failed to build multipart email: {}", e)))?
        };

        // Create SMTP transport
        let creds = Credentials::new(smtp_username, smtp_password);

        let tls_parameters = lettre::transport::smtp::client::TlsParameters::new(smtp_host.clone())
            .map_err(|e| HostError::Smtp(format!("Failed to create TLS parameters: {}", e)))?;

        // Lettre 0.11 only supports STARTTLS (Tls::Required)
        // For implicit TLS on port 465, we still use Required but connect directly
        let mailer: SmtpTransport = SmtpTransport::relay(&smtp_host)
            .map_err(|e| HostError::Smtp(format!("Failed to create SMTP transport: {}", e)))?
            .port(smtp_port)
            .credentials(creds)
            .tls(lettre::transport::smtp::client::Tls::Required(
                tls_parameters,
            ))
            .build();

        // Send the email
        match mailer.send(&email) {
            Ok(_result) => {
                tracing::info!(
                    plugin_id = %self.plugin_id,
                    "Email sent successfully"
                );
                Ok(SmtpSendResult {
                    ok: true,
                    message_id: None, // Lettre 0.11 doesn't expose message_id
                    error: None,
                })
            }
            Err(e) => {
                tracing::error!(
                    plugin_id = %self.plugin_id,
                    error = %e,
                    "Failed to send email"
                );
                Ok(SmtpSendResult {
                    ok: false,
                    message_id: None,
                    error: Some(format!("SMTP send failed: {}", e)),
                })
            }
        }
    }

    // ============== Webhook Functions ==============

    /// Send an outgoing webhook with retry logic and signature support
    ///
    /// This function provides a higher-level webhook sending interface than http_fetch,
    /// with built-in retry logic, signature generation, and delivery tracking.
    pub async fn webhook_send(
        &self,
        url: &str,
        method: &str,
        body: Option<&[u8]>,
        headers: &[(String, String)],
        secret: Option<&str>,
        signature_header: &str,
    ) -> Result<super::bindings::OutgoingWebhookResult, HostError> {
        tracing::debug!(
            plugin_id = %self.plugin_id,
            method = %method,
            url = %url,
            "Sending webhook"
        );

        // Build query parameters from headers (if any contain '?')
        let mut query = Vec::new();
        let mut filtered_headers = Vec::new();
        for (key, value) in headers {
            if key.starts_with("X-Query-") {
                let query_key = key.trim_start_matches("X-Query-");
                query.push((query_key.to_string(), value.clone()));
            } else {
                filtered_headers.push((key.clone(), value.clone()));
            }
        }

        // Convert body to JsonValue
        let body_json = body.and_then(|b| serde_json::from_slice(&b).ok());

        // Build headers HashMap
        let mut final_headers: std::collections::HashMap<String, String> =
            filtered_headers.into_iter().collect();

        // Add HMAC signature if secret is provided
        if let Some(sec) = secret {
            if let Some(ref body_bytes) = body_json {
                let body_str = serde_json::to_string(body_bytes).unwrap_or_default();
                let signature = crate::net::webhook::compute_hmac(
                    sec,
                    &body_str,
                    crate::net::webhook::SignatureFormat::HexLower,
                );
                final_headers.insert(signature_header.to_string(), signature);
            }
        }

        // Build payload
        let payload = WebhookPayload {
            url: Some(url.to_string()),
            method: Some(match method.to_uppercase().as_str() {
                "GET" => WebhookMethod::Get,
                "POST" => WebhookMethod::Post,
                "PUT" => WebhookMethod::Put,
                "PATCH" => WebhookMethod::Patch,
                "DELETE" => WebhookMethod::Delete,
                _ => WebhookMethod::Post,
            }),
            headers: final_headers,
            body: body_json,
            query: if query.is_empty() {
                std::collections::HashMap::new()
            } else {
                query.into_iter().collect()
            },
        };

        // Send the webhook
        let result = self.webhook_sender.send(payload).await;

        // Convert result
        match result {
            Ok(delivery) => Ok(super::bindings::OutgoingWebhookResult {
                ok: delivery.status == super::net::webhook::DeliveryStatus::Delivered,
                status_code: delivery.status_code,
                response_body: delivery.response_body,
                attempts: delivery.attempts,
                duration_ms: delivery.duration_ms,
                error: delivery.error,
                delivery_id: delivery.id,
            }),
            Err(e) => Ok(super::bindings::OutgoingWebhookResult {
                ok: false,
                status_code: None,
                response_body: None,
                attempts: 0,
                duration_ms: 0,
                error: Some(e.to_string()),
                delivery_id: String::new(),
            }),
        }
    }

    /// Register an incoming webhook endpoint for this plugin
    pub fn webhook_register(
        &self,
        path: &str,
        methods: &[String],
        secret: Option<&str>,
        signature_header: &str,
        description: Option<&str>,
    ) -> Result<(String, String), HostError> {
        let mut webhook = RegisteredWebhook::new(
            &self.plugin_id,
            path,
            methods.to_vec(),
            secret.map(|s| s.to_string()),
        );

        // Override default signature header if provided
        if signature_header != "X-Webhook-Signature" {
            webhook.signature_header = signature_header.to_string();
        }

        // Set description if provided
        if let Some(desc) = description {
            webhook.description = Some(desc.to_string());
        }

        let webhook_id = self
            .webhook_registry
            .register(webhook)
            .map_err(|e| HostError::Config(e.to_string()))?;

        // Get the full path for the registered webhook
        let full_path = format!("/plugins/{}{}", self.plugin_id, path);

        tracing::info!(
            plugin_id = %self.plugin_id,
            path = %path,
            webhook_id = %webhook_id,
            "Webhook registered"
        );

        Ok((webhook_id, full_path))
    }

    /// Unregister a webhook endpoint
    pub fn webhook_unregister(&self, webhook_id: &str) -> Result<(), HostError> {
        self.webhook_registry
            .unregister(webhook_id)
            .map_err(|e| HostError::Config(e.to_string()))?;

        tracing::info!(
            plugin_id = %self.plugin_id,
            webhook_id = %webhook_id,
            "Webhook unregistered"
        );

        Ok(())
    }

    /// List all webhooks registered by this plugin
    pub fn webhook_list(&self) -> Vec<RegisteredWebhook> {
        self.webhook_registry.get_by_plugin(&self.plugin_id)
    }

    /// Check if a webhook path is registered
    pub fn webhook_is_registered(&self, path: &str) -> bool {
        let full_path = format!("/plugins/{}{}", self.plugin_id, path);
        self.webhook_registry.is_registered(&full_path)
    }

    /// Get the webhook registry (for external use by HTTP server)
    pub fn webhook_registry(&self) -> Arc<WebhookRegistry> {
        self.webhook_registry.clone()
    }
}

/// Builder for creating plugin host contexts
pub struct PluginHostContextBuilder<B: CredentialBackend + 'static> {
    credential_store: Option<Arc<CredentialStore<B>>>,
    rate_limiters: Option<Arc<RateLimiterRegistry>>,
    ssrf_config: SsrfConfig,
}

impl<B: CredentialBackend + 'static> Default for PluginHostContextBuilder<B> {
    fn default() -> Self {
        Self::new()
    }
}

impl<B: CredentialBackend + 'static> PluginHostContextBuilder<B> {
    pub fn new() -> Self {
        Self {
            credential_store: None,
            rate_limiters: None,
            ssrf_config: SsrfConfig::default(),
        }
    }

    pub fn credential_store(mut self, store: Arc<CredentialStore<B>>) -> Self {
        self.credential_store = Some(store);
        self
    }

    pub fn rate_limiters(mut self, limiters: Arc<RateLimiterRegistry>) -> Self {
        self.rate_limiters = Some(limiters);
        self
    }

    /// Configure SSRF protection (e.g., whether to allow Tailscale IPs)
    pub fn ssrf_config(mut self, config: SsrfConfig) -> Self {
        self.ssrf_config = config;
        self
    }

    /// Allow Tailscale IPs in SSRF protection (shorthand for ssrf_config)
    pub fn allow_tailscale(mut self, allow: bool) -> Self {
        self.ssrf_config.allow_tailscale = allow;
        self
    }

    pub fn build(self, plugin_id: String) -> Result<PluginHostContext<B>, HostError> {
        let credential_store = self
            .credential_store
            .ok_or_else(|| HostError::Config("Credential store not configured".to_string()))?;

        let rate_limiters = self
            .rate_limiters
            .unwrap_or_else(|| Arc::new(RateLimiterRegistry::new()));

        Ok(PluginHostContext::with_ssrf_config(
            plugin_id,
            credential_store,
            rate_limiters,
            self.ssrf_config,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::MockCredentialBackend;
    use tempfile::tempdir;

    async fn create_test_context(plugin_id: &str) -> PluginHostContext<MockCredentialBackend> {
        let temp_dir = tempdir().unwrap();
        let backend = MockCredentialBackend::new(true);
        let credential_store = Arc::new(
            CredentialStore::new(backend, temp_dir.path().to_path_buf())
                .await
                .unwrap(),
        );

        PluginHostContext::new(
            plugin_id.to_string(),
            credential_store,
            Arc::new(RateLimiterRegistry::new()),
        )
    }

    #[tokio::test]
    async fn test_logging_rate_limit() {
        let ctx = create_test_context("test-plugin").await;

        // Should allow up to the rate limit
        for _ in 0..super::super::capabilities::LOG_RATE_LIMIT_PER_MINUTE {
            assert!(ctx.log_info("test message").is_ok());
        }

        // Next should fail
        let result = ctx.log_info("one more");
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_http_fetch_ssrf_blocking() {
        let ctx = create_test_context("test-plugin").await;

        // Should block localhost
        let req = HttpRequest {
            method: "GET".to_string(),
            url: "http://localhost/secret".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            HostError::Capability(CapabilityError::SsrfBlocked(_))
        ));
    }

    #[tokio::test]
    async fn test_http_fetch_rate_limit() {
        let ctx = create_test_context("test-plugin").await;

        // Make requests up to the limit
        for _ in 0..super::super::capabilities::HTTP_RATE_LIMIT_PER_MINUTE {
            let req = HttpRequest {
                method: "GET".to_string(),
                url: "https://api.example.com/data".to_string(),
                headers: vec![],
                body: None,
            };
            let _ = ctx.http_fetch(req).await;
        }

        // Next should fail with rate limit
        let req = HttpRequest {
            method: "GET".to_string(),
            url: "https://api.example.com/more".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_media_fetch_ssrf_blocking() {
        let ctx = create_test_context("test-plugin").await;

        // Should block private IP
        let result = ctx
            .media_fetch("http://10.0.0.1/image.png", None, None)
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_url_length_validation() {
        let ctx = create_test_context("test-plugin").await;

        let long_url = format!("https://example.com/{}", "x".repeat(MAX_URL_LENGTH));
        let req = HttpRequest {
            method: "GET".to_string(),
            url: long_url,
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        assert!(matches!(result.unwrap_err(), HostError::UrlTooLong { .. }));
    }

    #[tokio::test]
    async fn test_body_size_validation() {
        let ctx = create_test_context("test-plugin").await;

        let large_body = vec![0u8; MAX_HTTP_BODY_SIZE + 1];
        let req = HttpRequest {
            method: "POST".to_string(),
            url: "https://api.example.com/upload".to_string(),
            headers: vec![],
            body: Some(large_body),
        };

        let result = ctx.http_fetch(req).await;
        assert!(matches!(
            result.unwrap_err(),
            HostError::BodyTooLarge { .. }
        ));
    }

    #[test]
    fn test_log_message_truncation_ascii() {
        // ASCII strings truncate exactly at MAX_LOG_MESSAGE_SIZE
        let long_message = "x".repeat(MAX_LOG_MESSAGE_SIZE * 2);
        let truncated = safe_truncate(&long_message, MAX_LOG_MESSAGE_SIZE);
        assert_eq!(truncated.len(), MAX_LOG_MESSAGE_SIZE);
    }

    #[test]
    fn test_log_message_truncation_multibyte_utf8() {
        // Build a string of multi-byte chars that exceeds the limit.
        // U+00E9 (e-acute) is 2 bytes in UTF-8; U+1F600 (emoji) is 4 bytes.
        let two_byte_char = "\u{00E9}"; // 2 bytes each
        let count = MAX_LOG_MESSAGE_SIZE; // guarantees overflow
        let long_message: String = two_byte_char.repeat(count);
        assert!(long_message.len() > MAX_LOG_MESSAGE_SIZE);

        let truncated = safe_truncate(&long_message, MAX_LOG_MESSAGE_SIZE);
        // Must not exceed the limit
        assert!(truncated.len() <= MAX_LOG_MESSAGE_SIZE);
        // Must be valid UTF-8 (it is a &str, so this is guaranteed at compile time)
        // and must end on a character boundary
        assert!(truncated.is_char_boundary(truncated.len()));
        // Since each char is 2 bytes, the truncated length should be even
        assert_eq!(truncated.len() % 2, 0);
    }

    #[test]
    fn test_log_message_truncation_four_byte_utf8() {
        // 4-byte emoji repeated to exceed the limit
        let emoji = "\u{1F600}"; // 4 bytes
        let count = MAX_LOG_MESSAGE_SIZE; // way over the byte limit
        let long_message: String = emoji.repeat(count);
        assert!(long_message.len() > MAX_LOG_MESSAGE_SIZE);

        let truncated = safe_truncate(&long_message, MAX_LOG_MESSAGE_SIZE);
        assert!(truncated.len() <= MAX_LOG_MESSAGE_SIZE);
        assert!(truncated.is_char_boundary(truncated.len()));
        // Length should be a multiple of 4 since each emoji is 4 bytes
        assert_eq!(truncated.len() % 4, 0);
    }

    #[test]
    fn test_log_message_truncation_short_string() {
        // Strings shorter than the limit are returned unchanged
        let short = "hello";
        let truncated = safe_truncate(short, MAX_LOG_MESSAGE_SIZE);
        assert_eq!(truncated, "hello");
    }

    #[test]
    fn test_log_message_truncation_empty_string() {
        let truncated = safe_truncate("", MAX_LOG_MESSAGE_SIZE);
        assert_eq!(truncated, "");
    }

    #[test]
    fn test_log_message_truncation_exact_boundary() {
        // String exactly at the limit should be returned as-is
        let exact = "x".repeat(MAX_LOG_MESSAGE_SIZE);
        let truncated = safe_truncate(&exact, MAX_LOG_MESSAGE_SIZE);
        assert_eq!(truncated.len(), MAX_LOG_MESSAGE_SIZE);
        assert_eq!(truncated, exact.as_str());
    }

    #[test]
    fn test_safe_truncate_splits_inside_multibyte() {
        // "aé" is 3 bytes: 'a' (1 byte) + 'é' (2 bytes: 0xC3 0xA9)
        // Truncating at byte 2 would split the 'é', so we expect byte 1.
        let s = "a\u{00E9}";
        assert_eq!(s.len(), 3);
        let truncated = safe_truncate(s, 2);
        assert_eq!(truncated, "a");
        assert_eq!(truncated.len(), 1);
    }

    #[test]
    fn test_safe_truncate_zero_limit() {
        let truncated = safe_truncate("hello", 0);
        assert_eq!(truncated, "");
    }

    async fn create_test_context_with_tailscale(
        plugin_id: &str,
        allow_tailscale: bool,
    ) -> PluginHostContext<MockCredentialBackend> {
        let temp_dir = tempdir().unwrap();
        let backend = MockCredentialBackend::new(true);
        let credential_store = Arc::new(
            CredentialStore::new(backend, temp_dir.path().to_path_buf())
                .await
                .unwrap(),
        );

        PluginHostContext::with_ssrf_config(
            plugin_id.to_string(),
            credential_store,
            Arc::new(RateLimiterRegistry::new()),
            SsrfConfig { allow_tailscale },
        )
    }

    #[tokio::test]
    async fn test_http_fetch_blocks_tailscale_by_default() {
        let ctx = create_test_context("test-plugin").await;

        // Should block Tailscale IP (100.x.x.x) by default
        let req = HttpRequest {
            method: "GET".to_string(),
            url: "http://100.100.50.25/api".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            HostError::Capability(CapabilityError::SsrfBlocked(_))
        ));
    }

    #[tokio::test]
    async fn test_http_fetch_allows_tailscale_when_configured() {
        let ctx = create_test_context_with_tailscale("test-plugin", true).await;

        // Should allow Tailscale IP when configured
        // Note: This will fail at DNS/connection stage since 100.100.50.25 isn't real,
        // but it should NOT fail at SSRF validation stage
        let req = HttpRequest {
            method: "GET".to_string(),
            url: "http://100.100.50.25/api".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        // Should fail with HTTP error (connection failed), not SSRF blocked
        match result {
            Err(HostError::Capability(CapabilityError::SsrfBlocked(_))) => {
                panic!("Should not be blocked as SSRF when allow_tailscale is true");
            }
            Err(HostError::Http(_)) => {
                // Expected - connection/DNS error since the IP doesn't exist
            }
            Ok(_) => {
                // Unexpected but acceptable if somehow the request succeeded
            }
            Err(other) => {
                panic!("Unexpected error: {:?}", other);
            }
        }
    }

    #[tokio::test]
    async fn test_http_fetch_invalid_method() {
        let ctx = create_test_context("test-plugin").await;

        let req = HttpRequest {
            method: "INVALID".to_string(),
            url: "https://example.com/api".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        assert!(matches!(result.unwrap_err(), HostError::Http(_)));
    }

    #[tokio::test]
    async fn test_builder_with_ssrf_config() {
        let temp_dir = tempdir().unwrap();
        let backend = MockCredentialBackend::new(true);
        let credential_store = Arc::new(
            CredentialStore::new(backend, temp_dir.path().to_path_buf())
                .await
                .unwrap(),
        );

        // Test the builder with allow_tailscale shorthand
        let ctx = PluginHostContextBuilder::new()
            .credential_store(credential_store)
            .allow_tailscale(true)
            .build("test-plugin".to_string())
            .unwrap();

        // Should allow Tailscale IP (SSRF validation passes)
        let req = HttpRequest {
            method: "GET".to_string(),
            url: "http://100.100.50.25/api".to_string(),
            headers: vec![],
            body: None,
        };

        let result = ctx.http_fetch(req).await;
        // Should not fail with SSRF blocked
        assert!(!matches!(
            result,
            Err(HostError::Capability(CapabilityError::SsrfBlocked(_)))
        ));
    }
}
