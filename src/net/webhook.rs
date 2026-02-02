//! Webhook Connectors
//!
//! Provides webhook functionality for:
//! - Outgoing webhooks (send HTTP requests)
//! - Webhook delivery tracking
//! - Retry logic
//! - Signature verification

use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tracing::{debug, error, info};

/// Webhook configuration
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebhookConfig {
    /// Webhook URL
    pub url: String,
    /// HTTP method
    pub method: WebhookMethod,
    /// Custom headers
    pub headers: HashMap<String, String>,
    /// Timeout
    pub timeout_secs: u64,
    /// Retry configuration
    pub retry: WebhookRetryConfig,
    /// Auth type
    pub auth: Option<WebhookAuth>,
    /// Content type
    pub content_type: Option<String>,
}

/// HTTP method for webhooks
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum WebhookMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Default for WebhookMethod {
    fn default() -> Self {
        WebhookMethod::Post
    }
}

/// Webhook retry configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookRetryConfig {
    /// Maximum retries
    pub max_retries: u32,
    /// Initial delay
    pub initial_delay_ms: u64,
    /// Max delay
    pub max_delay_ms: u64,
    /// Exponential backoff multiplier
    pub backoff_multiplier: f64,
    /// Random jitter factor (0.0-1.0)
    pub jitter: f64,
}

impl Default for WebhookRetryConfig {
    fn default() -> Self {
        Self {
            max_retries: 3,
            initial_delay_ms: 1000,
            max_delay_ms: 30000,
            backoff_multiplier: 2.0,
            jitter: 0.1,
        }
    }
}

/// Webhook authentication
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum WebhookAuth {
    /// Bearer token
    Bearer { token: String },
    /// Basic auth
    Basic { username: String, password: String },
    /// API key
    ApiKey { key_name: String, key_value: String },
    /// HMAC signature
    Hmac {
        secret: String,
        signature_header: String,
        signature_format: SignatureFormat,
    },
}

/// HMAC signature format
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum SignatureFormat {
    /// Hex lowercase
    HexLower,
    /// Hex uppercase
    HexUpper,
    /// Base64
    Base64,
}

/// Webhook payload
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookPayload {
    /// URL (can override config URL)
    pub url: Option<String>,
    /// Method (can override config method)
    pub method: Option<WebhookMethod>,
    /// Headers to merge
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// Body content
    #[serde(default)]
    pub body: Option<serde_json::Value>,
    /// Query parameters
    #[serde(default)]
    pub query: HashMap<String, String>,
}

/// Webhook delivery status
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Pending,
    InFlight,
    Delivered,
    Failed,
    RetryScheduled,
    Cancelled,
}

/// Webhook delivery result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryResult {
    /// Delivery ID
    pub id: String,
    /// Final status
    pub status: DeliveryStatus,
    /// HTTP status code
    pub status_code: Option<u16>,
    /// Response body (truncated)
    pub response_body: Option<String>,
    /// Total attempts
    pub attempts: u32,
    /// Total duration ms
    pub duration_ms: u64,
    /// Error message if failed
    pub error: Option<String>,
}

/// Webhook delivery tracker
#[derive(Debug)]
pub struct WebhookTracker {
    deliveries: RwLock<HashMap<String, DeliveryResult>>,
    config: WebhookConfig,
}

impl WebhookTracker {
    /// Create a new tracker
    pub fn new(config: WebhookConfig) -> Arc<Self> {
        Arc::new(Self {
            deliveries: RwLock::new(HashMap::new()),
            config,
        })
    }

    /// Track a new delivery
    pub fn track(&self, delivery_id: &str) {
        let mut deliveries = self.deliveries.write().unwrap();
        deliveries.insert(
            delivery_id.to_string(),
            DeliveryResult {
                id: delivery_id.to_string(),
                status: DeliveryStatus::Pending,
                status_code: None,
                response_body: None,
                attempts: 0,
                duration_ms: 0,
                error: None,
            },
        );
    }

    /// Update delivery status
    pub fn update_status(&self, delivery_id: &str, status: DeliveryStatus) {
        let mut deliveries = self.deliveries.write().unwrap();
        if let Some(result) = deliveries.get_mut(delivery_id) {
            result.status = status;
        }
    }

    /// Get delivery result
    pub fn get_result(&self, delivery_id: &str) -> Option<DeliveryResult> {
        self.deliveries.read().unwrap().get(delivery_id).cloned()
    }

    /// List all deliveries
    pub fn list_deliveries(&self) -> Vec<DeliveryResult> {
        self.deliveries.read().unwrap().values().cloned().collect()
    }
}

/// Webhook sender
#[derive(Debug)]
pub struct WebhookSender {
    client: reqwest::Client,
    tracker: Option<Arc<WebhookTracker>>,
    default_config: WebhookConfig,
}

impl WebhookSender {
    /// Create a new webhook sender
    pub fn new(default_config: Option<WebhookConfig>) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(
                default_config.as_ref().map_or(30, |c| c.timeout_secs),
            ))
            .build()
            .expect("Failed to build reqwest client");

        Arc::new(Self {
            client,
            tracker: None,
            default_config: default_config.unwrap_or_default(),
        })
    }

    /// Set tracker
    pub fn with_tracker(mut self, tracker: Arc<WebhookTracker>) -> Self {
        self.tracker = Some(tracker);
        self
    }

    /// Send a webhook
    pub async fn send(&self, payload: WebhookPayload) -> Result<DeliveryResult, WebhookError> {
        let config = &self.default_config;
        let url = payload.url.as_ref().unwrap_or(&config.url);
        let method = payload.method.unwrap_or(config.method);

        let start_time = std::time::Instant::now();
        let mut attempts = 0;
        let mut _last_error = None;

        // Generate delivery ID
        let delivery_id = format!("wh-{}", uuid::Uuid::new_v4());

        // Track if tracker is set
        if let Some(tracker) = &self.tracker {
            tracker.track(&delivery_id);
        }

        // Retry loop
        let result = loop {
            attempts += 1;

            if let Some(tracker) = &self.tracker {
                tracker.update_status(&delivery_id, DeliveryStatus::InFlight);
            }

            match self
                .execute_request(url, method.clone(), payload.clone(), config)
                .await
            {
                Ok(response) => {
                    if let Some(tracker) = &self.tracker {
                        tracker.update_status(&delivery_id, DeliveryStatus::Delivered);
                    }

                    break Ok(DeliveryResult {
                        id: delivery_id,
                        status: DeliveryStatus::Delivered,
                        status_code: Some(response.status().as_u16()),
                        response_body: Some(
                            response
                                .text()
                                .await
                                .ok()
                                .map(|s| s.chars().take(1000).collect())
                                .unwrap_or_default(),
                        ),
                        attempts,
                        duration_ms: start_time.elapsed().as_millis() as u64,
                        error: None,
                    });
                }
                Err(e) => {
                    _last_error = Some(e.to_string());

                    if attempts >= config.retry.max_retries + 1 {
                        if let Some(tracker) = &self.tracker {
                            tracker.update_status(&delivery_id, DeliveryStatus::Failed);
                        }
                        break Err(WebhookError::MaxRetriesExceeded(_last_error.unwrap()));
                    }

                    // Calculate delay with backoff
                    let delay = self.calculate_delay(attempts, &config.retry);

                    if let Some(tracker) = &self.tracker {
                        tracker.update_status(&delivery_id, DeliveryStatus::RetryScheduled);
                    }

                    tokio::time::sleep(delay).await;
                }
            }
        };

        // Update final result
        if let Some(_tracker) = &self.tracker {
            if let Ok(ref result) = result {
                let _final_result = result.clone();
                // Update with final status
            }
        }

        result
    }

    /// Execute the HTTP request
    async fn execute_request(
        &self,
        url: &str,
        method: WebhookMethod,
        payload: WebhookPayload,
        config: &WebhookConfig,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let mut request = match method {
            WebhookMethod::Get => self.client.get(url),
            WebhookMethod::Post => self.client.post(url),
            WebhookMethod::Put => self.client.put(url),
            WebhookMethod::Patch => self.client.patch(url),
            WebhookMethod::Delete => self.client.delete(url),
        };

        // Add headers from config
        for (key, value) in &config.headers {
            request = request.header(key, value);
        }

        // Add headers from payload
        for (key, value) in &payload.headers {
            request = request.header(key, value);
        }

        // Add authentication
        if let Some(auth) = &config.auth {
            match auth {
                WebhookAuth::Bearer { token } => {
                    request = request.bearer_auth(token);
                }
                WebhookAuth::Basic { username, password } => {
                    request = request.basic_auth(username, Some(password));
                }
                WebhookAuth::ApiKey {
                    key_name,
                    key_value,
                } => {
                    request = request.header(key_name, key_value);
                }
                WebhookAuth::Hmac {
                    secret,
                    signature_header,
                    signature_format,
                } => {
                    // Compute HMAC signature
                    let body = payload
                        .body
                        .as_ref()
                        .map(|b| b.to_string())
                        .unwrap_or_default();
                    let signature = compute_hmac(secret, &body, signature_format.clone());
                    request = request.header(signature_header, signature);
                }
            }
        }

        // Add query parameters
        if !payload.query.is_empty() {
            let query: Vec<(&str, &str)> = payload
                .query
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            request = request.query(&query);
        }

        // Add body
        if let Some(body) = &payload.body {
            let content_type = config
                .content_type
                .as_ref()
                .map_or("application/json", |s| s.as_str());
            request = request.header("Content-Type", content_type);
            request = request.json(body);
        }

        request.send().await
    }

    /// Calculate retry delay
    fn calculate_delay(&self, attempt: u32, retry: &WebhookRetryConfig) -> Duration {
        let base_delay =
            retry.initial_delay_ms as f64 * retry.backoff_multiplier.powf(attempt as f64 - 1.0);
        let delay = base_delay.min(retry.max_delay_ms as f64);

        // Add jitter
        let jitter_range = delay * retry.jitter;
        let jitter = (rand::random::<f64>() * jitter_range * 2.0) - jitter_range;

        Duration::from_millis((delay + jitter).max(0.0) as u64)
    }
}

/// Compute HMAC signature
pub fn compute_hmac(secret: &str, body: &str, format: SignatureFormat) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;

    type HmacSha256 = Hmac<Sha256>;

    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC can take any key size");
    mac.update(body.as_bytes());
    let signature = mac.finalize().into_bytes();

    match format {
        SignatureFormat::HexLower => hex::encode(signature).to_lowercase(),
        SignatureFormat::HexUpper => hex::encode(signature).to_uppercase(),
        SignatureFormat::Base64 => BASE64.encode(signature),
    }
}

/// Webhook error
#[derive(Debug, thiserror::Error)]
pub enum WebhookError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("Maximum retries exceeded: {0}")]
    MaxRetriesExceeded(String),

    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Signature verification failed: {0}")]
    SignatureVerificationFailed(String),

    #[error("Webhook not found: {0}")]
    NotFound(String),
}

// ============== Webhook Registration for Plugins ==============

/// Registered webhook endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisteredWebhook {
    /// Unique identifier for this webhook registration
    pub id: String,
    /// Plugin ID that owns this webhook
    pub plugin_id: String,
    /// The path this webhook is registered for (relative to plugin namespace)
    pub path: String,
    /// The full registered path (including plugin namespace)
    pub full_path: String,
    /// HTTP methods allowed for this webhook
    pub methods: Vec<String>,
    /// Whether this webhook is active
    pub active: bool,
    /// Optional secret for signature verification
    pub secret: Option<String>,
    /// Signature header name (default: X-Webhook-Signature)
    pub signature_header: String,
    /// Signature format
    pub signature_format: SignatureFormat,
    /// Timestamp when registered
    pub registered_at: chrono::DateTime<chrono::Utc>,
    /// Optional description
    pub description: Option<String>,
}

impl RegisteredWebhook {
    /// Create a new webhook registration
    pub fn new(plugin_id: &str, path: &str, methods: Vec<String>, secret: Option<String>) -> Self {
        let full_path = format!("/plugins/{}{}", plugin_id, path);
        Self {
            id: format!("wh-reg-{}", uuid::Uuid::new_v4()),
            plugin_id: plugin_id.to_string(),
            path: path.to_string(),
            full_path,
            methods,
            active: true,
            secret,
            signature_header: "X-Webhook-Signature".to_string(),
            signature_format: SignatureFormat::HexLower,
            registered_at: chrono::Utc::now(),
            description: None,
        }
    }

    /// Generate HMAC signature for a payload
    pub fn generate_signature(&self, body: &[u8]) -> Option<String> {
        self.secret.as_ref().map(|secret| {
            compute_hmac(
                secret,
                std::str::from_utf8(body).unwrap_or_default(),
                self.signature_format,
            )
        })
    }

    /// Verify HMAC signature for a payload
    pub fn verify_signature(&self, body: &[u8], signature: &str) -> bool {
        if let Some(expected) = self.generate_signature(body) {
            // Support different signature formats for comparison
            match self.signature_format {
                SignatureFormat::HexLower => signature.eq_ignore_ascii_case(&expected),
                SignatureFormat::HexUpper => signature.eq_ignore_ascii_case(&expected),
                SignatureFormat::Base64 => signature == expected,
            }
        } else {
            false // No secret configured, can't verify
        }
    }
}

/// Registry of all registered webhook endpoints
#[derive(Debug, Default)]
pub struct WebhookRegistry {
    /// Registered webhooks by ID
    by_id: RwLock<HashMap<String, RegisteredWebhook>>,
    /// Registered webhooks by full path
    by_path: RwLock<HashMap<String, String>>, // path -> webhook_id
}

impl WebhookRegistry {
    /// Create a new webhook registry
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            by_id: RwLock::new(HashMap::new()),
            by_path: RwLock::new(HashMap::new()),
        })
    }

    /// Register a webhook endpoint
    pub fn register(&self, webhook: RegisteredWebhook) -> Result<String, WebhookError> {
        let webhook_id = webhook.id.clone();

        // Validate path format
        let path = &webhook.full_path;
        if !path.starts_with("/plugins/") {
            return Err(WebhookError::Config(
                "Webhook path must start with /plugins/".to_string(),
            ));
        }

        // Check for duplicate paths
        {
            let by_path = self.by_path.read().unwrap();
            if by_path.contains_key(path) {
                return Err(WebhookError::Config(format!(
                    "Webhook path already registered: {}",
                    path
                )));
            }
        }

        // Store the webhook
        {
            let mut by_id = self.by_id.write().unwrap();
            let mut by_path = self.by_path.write().unwrap();
            by_id.insert(webhook_id.clone(), webhook.clone());
            by_path.insert(path.to_string(), webhook_id.clone());
        }

        tracing::info!(
            plugin_id = %webhook.plugin_id,
            path = %path,
            webhook_id = %webhook_id,
            "Webhook registered"
        );

        Ok(webhook_id)
    }

    /// Unregister a webhook endpoint
    pub fn unregister(&self, webhook_id: &str) -> Result<(), WebhookError> {
        let webhook = {
            let mut by_id = self.by_id.write().unwrap();
            by_id.remove(webhook_id).ok_or_else(|| {
                WebhookError::NotFound(format!("Webhook not found: {}", webhook_id))
            })?
        };

        {
            let mut by_path = self.by_path.write().unwrap();
            by_path.remove(&webhook.full_path);
        }

        tracing::info!(
            plugin_id = %webhook.plugin_id,
            path = %webhook.full_path,
            webhook_id = %webhook_id,
            "Webhook unregistered"
        );

        Ok(())
    }

    /// Unregister all webhooks for a plugin
    pub fn unregister_by_plugin(&self, plugin_id: &str) {
        let mut by_id = self.by_id.write().unwrap();
        let mut by_path = self.by_path.write().unwrap();

        let to_remove: Vec<String> = by_id
            .iter()
            .filter(|(_, w)| w.plugin_id == plugin_id)
            .map(|(id, _)| id.clone())
            .collect();

        for id in &to_remove {
            if let Some(webhook) = by_id.remove(id) {
                by_path.remove(&webhook.full_path);
            }
        }

        tracing::info!(plugin_id = %plugin_id, count = %to_remove.len(), "All webhooks unregistered for plugin");
    }

    /// Get a webhook by ID
    pub fn get(&self, webhook_id: &str) -> Option<RegisteredWebhook> {
        self.by_id.read().unwrap().get(webhook_id).cloned()
    }

    /// Get a webhook by full path
    pub fn get_by_path(&self, path: &str) -> Option<RegisteredWebhook> {
        self.by_path
            .read()
            .unwrap()
            .get(path)
            .and_then(|id| self.by_id.read().unwrap().get(id).cloned())
    }

    /// Get all webhooks for a plugin
    pub fn get_by_plugin(&self, plugin_id: &str) -> Vec<RegisteredWebhook> {
        self.by_id
            .read()
            .unwrap()
            .values()
            .filter(|w| w.plugin_id == plugin_id)
            .cloned()
            .collect()
    }

    /// Check if a path is registered
    pub fn is_registered(&self, path: &str) -> bool {
        self.by_path.read().unwrap().contains_key(path)
    }

    /// List all registered paths
    pub fn list_paths(&self) -> Vec<String> {
        self.by_path.read().unwrap().keys().cloned().collect()
    }

    /// Get total count of registered webhooks
    pub fn count(&self) -> usize {
        self.by_id.read().unwrap().len()
    }
}

/// Incoming webhook request with verification context
#[derive(Debug, Clone)]
pub struct IncomingWebhookRequest {
    /// The raw HTTP request data
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub query: Option<String>,
    /// Signature from the request (if present)
    pub signature: Option<String>,
    /// Timestamp from the request (if present)
    pub timestamp: Option<String>,
}

/// Verify webhook signature from incoming request
pub fn verify_webhook_signature(
    webhook: &RegisteredWebhook,
    body: &[u8],
    signature_header: &str,
    headers: &[(String, String)],
) -> bool {
    // Extract signature from headers
    let signature = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(signature_header))
        .map(|(_, value)| value.clone());

    match signature {
        Some(sig) => webhook.verify_signature(body, &sig),
        None => {
            // If no signature provided and webhook has a secret, verification fails
            webhook.secret.is_none()
        }
    }
}

/// Predefined webhook templates
pub mod templates {
    use super::*;

    /// Slack webhook
    pub fn slack_webhook(webhook_url: &str) -> WebhookConfig {
        WebhookConfig {
            url: webhook_url.to_string(),
            method: WebhookMethod::Post,
            headers: [("Content-Type".to_string(), "application/json".to_string())]
                .iter()
                .cloned()
                .collect(),
            timeout_secs: 30,
            retry: WebhookRetryConfig::default(),
            auth: None,
            content_type: Some("application/json".to_string()),
        }
    }

    /// Discord webhook
    pub fn discord_webhook(webhook_url: &str) -> WebhookConfig {
        WebhookConfig {
            url: webhook_url.to_string(),
            method: WebhookMethod::Post,
            headers: [("Content-Type".to_string(), "application/json".to_string())]
                .iter()
                .cloned()
                .collect(),
            timeout_secs: 30,
            retry: WebhookRetryConfig::default(),
            auth: None,
            content_type: Some("application/json".to_string()),
        }
    }

    /// Generic JSON webhook
    pub fn json_webhook(url: &str) -> WebhookConfig {
        WebhookConfig {
            url: url.to_string(),
            method: WebhookMethod::Post,
            headers: HashMap::new(),
            timeout_secs: 30,
            retry: WebhookRetryConfig::default(),
            auth: None,
            content_type: Some("application/json".to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_webhook_config_default() {
        let config = WebhookConfig::default();
        assert_eq!(config.method, WebhookMethod::Post);
        assert_eq!(config.timeout_secs, 30);
    }

    #[test]
    fn test_retry_config_default() {
        let retry = WebhookRetryConfig::default();
        assert_eq!(retry.max_retries, 3);
        assert_eq!(retry.initial_delay_ms, 1000);
    }

    #[test]
    fn test_slack_template() {
        let template = templates::slack_webhook("https://hooks.slack.com/xxx");
        assert_eq!(template.method, WebhookMethod::Post);
        assert!(template.headers.contains_key("Content-Type"));
    }

    // ============== Webhook Registration Tests ==============

    #[test]
    fn test_registered_webhook_creation() {
        let webhook = RegisteredWebhook::new(
            "my-plugin",
            "/events",
            vec!["POST".to_string()],
            Some("secret123".to_string()),
        );

        assert!(webhook.id.starts_with("wh-reg-"));
        assert_eq!(webhook.plugin_id, "my-plugin");
        assert_eq!(webhook.path, "/events");
        assert_eq!(webhook.full_path, "/plugins/my-plugin/events");
        assert_eq!(webhook.methods, vec!["POST"]);
        assert!(webhook.active);
        assert!(webhook.secret.is_some());
    }

    #[test]
    fn test_registered_webhook_signature_generation() {
        let webhook = RegisteredWebhook::new(
            "my-plugin",
            "/events",
            vec!["POST".to_string()],
            Some("my-secret".to_string()),
        );

        let body = b"{\"event\":\"test\"}";
        let signature = webhook.generate_signature(body);

        assert!(signature.is_some());
        assert!(!signature.unwrap().is_empty());
    }

    #[test]
    fn test_registered_webhook_signature_verification() {
        let webhook = RegisteredWebhook::new(
            "my-plugin",
            "/events",
            vec!["POST".to_string()],
            Some("my-secret".to_string()),
        );

        let body = b"{\"event\":\"test\"}";
        let signature = webhook.generate_signature(body).unwrap();

        assert!(webhook.verify_signature(body, &signature));
        assert!(!webhook.verify_signature(body, "invalid-signature"));
    }

    #[test]
    fn test_registered_webhook_no_secret() {
        let webhook = RegisteredWebhook::new(
            "my-plugin",
            "/events",
            vec!["POST".to_string()],
            None, // No secret
        );

        let body = b"test";
        // Should return false for verification when no secret
        assert!(!webhook.verify_signature(body, "any-signature"));
    }

    #[test]
    fn test_webhook_registry_registration() {
        let registry = WebhookRegistry::new();

        let webhook =
            RegisteredWebhook::new("my-plugin", "/webhook", vec!["POST".to_string()], None);

        let id = registry.register(webhook).unwrap();
        assert!(id.starts_with("wh-reg-"));

        // Verify it's registered
        assert!(registry.is_registered("/plugins/my-plugin/webhook"));
        assert_eq!(registry.count(), 1);
    }

    #[test]
    fn test_webhook_registry_duplicate_path() {
        let registry = WebhookRegistry::new();

        let webhook1 =
            RegisteredWebhook::new("plugin-a", "/webhook", vec!["POST".to_string()], None);

        let webhook2 =
            RegisteredWebhook::new("plugin-b", "/webhook", vec!["POST".to_string()], None);

        registry.register(webhook1).unwrap();

        // Duplicate should fail
        assert!(registry.register(webhook2).is_err());
    }

    #[test]
    fn test_webhook_registry_unregister() {
        let registry = WebhookRegistry::new();

        let webhook =
            RegisteredWebhook::new("my-plugin", "/webhook", vec!["POST".to_string()], None);

        let id = registry.register(webhook).unwrap();
        assert_eq!(registry.count(), 1);

        registry.unregister(&id).unwrap();
        assert_eq!(registry.count(), 0);
        assert!(!registry.is_registered("/plugins/my-plugin/webhook"));
    }

    #[test]
    fn test_webhook_registry_get_by_plugin() {
        let registry = WebhookRegistry::new();

        let webhook1 =
            RegisteredWebhook::new("plugin-a", "/webhook1", vec!["POST".to_string()], None);

        let webhook2 =
            RegisteredWebhook::new("plugin-a", "/webhook2", vec!["POST".to_string()], None);

        let webhook3 =
            RegisteredWebhook::new("plugin-b", "/webhook", vec!["POST".to_string()], None);

        registry.register(webhook1).unwrap();
        registry.register(webhook2).unwrap();
        registry.register(webhook3).unwrap();

        let plugin_a_webhooks = registry.get_by_plugin("plugin-a");
        assert_eq!(plugin_a_webhooks.len(), 2);

        let plugin_b_webhooks = registry.get_by_plugin("plugin-b");
        assert_eq!(plugin_b_webhooks.len(), 1);
    }

    #[test]
    fn test_webhook_registry_unregister_by_plugin() {
        let registry = WebhookRegistry::new();

        let webhook1 =
            RegisteredWebhook::new("plugin-a", "/webhook1", vec!["POST".to_string()], None);

        let webhook2 =
            RegisteredWebhook::new("plugin-a", "/webhook2", vec!["POST".to_string()], None);

        let webhook3 =
            RegisteredWebhook::new("plugin-b", "/webhook", vec!["POST".to_string()], None);

        registry.register(webhook1).unwrap();
        registry.register(webhook2).unwrap();
        registry.register(webhook3).unwrap();
        assert_eq!(registry.count(), 3);

        registry.unregister_by_plugin("plugin-a");
        assert_eq!(registry.count(), 1);

        let remaining = registry.get_by_plugin("plugin-b");
        assert_eq!(remaining.len(), 1);
    }

    #[test]
    fn test_verify_webhook_signature_from_headers() {
        let webhook = RegisteredWebhook::new(
            "my-plugin",
            "/events",
            vec!["POST".to_string()],
            Some("secret123".to_string()),
        );

        let body = b"test payload";
        let signature = webhook.generate_signature(body).unwrap();

        let headers = vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("X-Webhook-Signature".to_string(), signature),
        ];

        assert!(verify_webhook_signature(
            &webhook,
            body,
            "X-Webhook-Signature",
            &headers
        ));
    }
}
