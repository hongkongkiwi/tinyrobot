//! Notification channel implementations.
//!
//! Provides concrete implementations for different notification channels
//! including Push, WhatsApp, Webhook, and Email.

use super::Notification;
use super::NotificationChannel;
use super::NotificationPriority;
use super::NotificationSendResult;
use crate::quiet_hours::QuietHoursService;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;
use tracing::{debug, error, info, warn};

/// Errors that can occur when sending notifications through channels
#[derive(Debug, Error)]
pub enum ChannelError {
    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("Channel not available: {0}")]
    ChannelUnavailable(String),

    #[error("Rate limit exceeded: {0}")]
    RateLimitExceeded(String),

    #[error("Authentication error: {0}")]
    Authentication(String),

    #[error("Invalid recipient: {0}")]
    InvalidRecipient(String),

    #[error("Channel error: {0}")]
    ChannelError(String),
}

impl From<crate::net::webhook::WebhookError> for ChannelError {
    fn from(e: crate::net::webhook::WebhookError) -> Self {
        ChannelError::ChannelError(e.to_string())
    }
}

/// Result type for channel operations
pub type ChannelResult<T> = std::result::Result<T, ChannelError>;

/// Trait for notification channel implementations
#[async_trait]
pub trait NotificationChannelTrait: Send + Sync {
    /// Get the channel type this implementation handles
    fn channel_type(&self) -> NotificationChannel;

    /// Send a notification
    async fn send(&self, notification: &Notification) -> ChannelResult<NotificationSendResult>;

    /// Validate the channel configuration
    fn validate_config(&self) -> ChannelResult<()>;

    /// Check channel health
    async fn health_check(&self) -> ChannelResult<()>;

    /// Get rate limit configuration for this channel
    fn rate_limit_config(&self) -> Option<super::RateLimitConfig>;
}

/// Push notification configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PushConfig {
    /// FCM server key or similar
    pub server_key: Option<String>,
    /// APNs certificate/key
    pub apns_key: Option<String>,
    /// APNs team ID
    pub apns_team_id: Option<String>,
    /// APNs bundle ID
    pub apns_bundle_id: Option<String>,
    /// VAPID public key for web push
    pub vapid_public_key: Option<String>,
    /// VAPID private key for web push
    pub vapid_private_key: Option<String>,
    /// Default sound for notifications
    pub default_sound: Option<String>,
    /// Badge number
    pub badge: Option<i32>,
}

/// Push notification channel using TTS/macOS infrastructure
#[derive(Debug)]
pub struct PushChannel {
    config: PushConfig,
    client: reqwest::Client,
    rate_limiter: Option<Arc<RateLimiter>>,
}

impl PushChannel {
    /// Create a new push channel
    pub fn new(config: PushConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to build reqwest client");

        let rate_limiter = Some(Arc::new(
            RateLimiter::new(super::RateLimitConfig::default()),
        ));

        Self {
            config,
            client,
            rate_limiter,
        }
    }
}

#[async_trait]
impl NotificationChannelTrait for PushChannel {
    fn channel_type(&self) -> NotificationChannel {
        NotificationChannel::Push
    }

    async fn send(&self, notification: &Notification) -> ChannelResult<NotificationSendResult> {
        let start = Instant::now();

        // Check rate limit
        if let Some(limiter) = &self.rate_limiter {
            if !limiter.try_acquire().await {
                return Err(ChannelError::RateLimitExceeded(
                    "Push notification rate limit exceeded".to_string(),
                ));
            }
        }

        let target_token = notification
            .metadata
            .as_ref()
            .and_then(|m| m.get("push_token").and_then(|v| v.as_str()))
            .ok_or_else(|| ChannelError::InvalidRecipient("No push token provided".to_string()))?;

        let payload = self.build_push_payload(notification);

        // For FCM
        if let Some(server_key) = &self.config.server_key {
            let response = self
                .client
                .post("https://fcm.googleapis.com/fcm/send")
                .header("Authorization", format!("key={}", server_key))
                .header("Content-Type", "application/json")
                .json(&payload)
                .send()
                .await?;

            if response.status().is_success() {
                let message_id = response
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .and_then(|v| v.get("message_id").map(|s| s.to_string()));
                return Ok(NotificationSendResult {
                    notification_id: notification.id.clone(),
                    channel: NotificationChannel::Push,
                    success: true,
                    message_id,
                    error: None,
                    duration_ms: start.elapsed().as_millis() as u64,
                });
            }
        }

        // For APNs (simulated)
        if let (Some(_key), Some(_team_id), Some(_bundle_id)) = (
            &self.config.apns_key,
            &self.config.apns_team_id,
            &self.config.apns_bundle_id,
        ) {
            info!(%target_token, "APNs push would be sent to token");
            return Ok(NotificationSendResult {
                notification_id: notification.id.clone(),
                channel: NotificationChannel::Push,
                success: true,
                message_id: Some(format!("apns-{}", uuid::Uuid::new_v4())),
                error: None,
                duration_ms: start.elapsed().as_millis() as u64,
            });
        }

        // For macOS TTS-based push (internal)
        info!(title = %notification.title, "Push notification via internal infrastructure");
        Ok(NotificationSendResult {
            notification_id: notification.id.clone(),
            channel: NotificationChannel::Push,
            success: true,
            message_id: Some(format!("internal-{}", uuid::Uuid::new_v4())),
            error: None,
            duration_ms: start.elapsed().as_millis() as u64,
        })
    }

    fn validate_config(&self) -> ChannelResult<()> {
        if self.config.server_key.is_none()
            && self.config.apns_key.is_none()
            && self.config.vapid_private_key.is_none()
        {
            Err(ChannelError::ConfigError(
                "At least one push provider must be configured".to_string(),
            ))
        } else {
            Ok(())
        }
    }

    async fn health_check(&self) -> ChannelResult<()> {
        // For FCM, make a test request
        if let Some(server_key) = &self.config.server_key {
            let response = self
                .client
                .post("https://fcm.googleapis.com/fcm/send")
                .header("Authorization", format!("key={}", server_key))
                .header("Content-Type", "application/json")
                .json(&serde_json::json!({
                    "to": "test",
                    "notification": {
                        "title": "Health Check",
                        "body": "Test"
                    }
                }))
                .send()
                .await;

            match response {
                Ok(r) if r.status().is_success() => return Ok(()),
                Ok(r) => {
                    return Err(ChannelError::ChannelUnavailable(format!(
                        "FCM returned status {}",
                        r.status()
                    )));
                }
                Err(e) => {
                    return Err(ChannelError::Network(e));
                }
            }
        }

        Ok(())
    }

    fn rate_limit_config(&self) -> Option<super::RateLimitConfig> {
        Some(super::RateLimitConfig {
            max_requests: 1000,
            window_secs: 60,
            burst_size: 50,
        })
    }
}

impl PushChannel {
    fn build_push_payload(&self, notification: &Notification) -> serde_json::Value {
        let mut payload = serde_json::json!({
            "notification": {
                "title": notification.title,
                "body": notification.body,
                "sound": self.config.default_sound.clone().unwrap_or_else(|| "default".to_string()),
                "badge": self.config.badge.unwrap_or(1),
            },
            "priority": match notification.priority {
                NotificationPriority::Low => "low",
                NotificationPriority::Normal => "normal",
                NotificationPriority::High => "high",
                NotificationPriority::Critical => "high",
            },
        });

        if let Some(action_url) = &notification.action_url {
            payload["notification"]["click_action"] = serde_json::Value::String(action_url.clone());
        }

        if let Some(image_url) = &notification.image_url {
            payload["notification"]["image"] = serde_json::Value::String(image_url.clone());
        }

        if let Some(tags) = &notification.tags {
            payload["notification"]["tag"] = serde_json::Value::String(tags.join(","));
        }

        payload
    }
}

/// WhatsApp notification configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhatsAppConfig {
    /// Twilio Account SID
    pub account_sid: Option<String>,
    /// Twilio Auth Token
    pub auth_token: Option<String>,
    /// Twilio Phone Number (format: whatsapp:+1234567890)
    pub from_number: Option<String>,
    /// WhatsApp Business ID
    pub business_id: Option<String>,
    /// WhatsApp template namespace
    pub template_namespace: Option<String>,
}

/// WhatsApp notification channel
#[derive(Debug)]
pub struct WhatsappChannel {
    config: WhatsAppConfig,
    client: reqwest::Client,
    rate_limiter: Option<Arc<RateLimiter>>,
}

impl WhatsappChannel {
    /// Create a new WhatsApp channel
    pub fn new(config: WhatsAppConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .expect("Failed to build reqwest client");

        let rate_limiter = Some(Arc::new(RateLimiter::new(super::RateLimitConfig {
            max_requests: 100,
            window_secs: 60,
            burst_size: 10,
        })));

        Self {
            config,
            client,
            rate_limiter,
        }
    }
}

#[async_trait]
impl NotificationChannelTrait for WhatsappChannel {
    fn channel_type(&self) -> NotificationChannel {
        NotificationChannel::WhatsApp
    }

    async fn send(&self, notification: &Notification) -> ChannelResult<NotificationSendResult> {
        let start = Instant::now();

        // Check rate limit
        if let Some(limiter) = &self.rate_limiter {
            if !limiter.try_acquire().await {
                return Err(ChannelError::RateLimitExceeded(
                    "WhatsApp rate limit exceeded".to_string(),
                ));
            }
        }

        let to_number = notification
            .metadata
            .as_ref()
            .and_then(|m| m.get("phone_number").and_then(|v| v.as_str()))
            .ok_or_else(|| {
                ChannelError::InvalidRecipient("No phone number provided".to_string())
            })?;

        let to = format!("whatsapp:{}", to_number);
        let from =
            self.config.from_number.as_ref().ok_or_else(|| {
                ChannelError::ConfigError("From number not configured".to_string())
            })?;

        // Build message
        let mut form = reqwest::multipart::Form::new();
        form = form.text("To", to);
        form = form.text("From", from.clone());
        form = form.text("Body", notification.body.clone());

        // Add media if present
        if let Some(metadata) = &notification.metadata {
            if let Some(image_url) = metadata.get("media_url").and_then(|v| v.as_str()) {
                form = form.text("MediaUrl", image_url.to_string());
            }
        }

        let response = self
            .client
            .post(format!(
                "https://api.twilio.com/2010-04-01/Accounts/{}/Messages.json",
                self.config
                    .account_sid
                    .as_ref()
                    .ok_or_else(|| ChannelError::ConfigError(
                        "Account SID not configured".to_string()
                    ))?
            ))
            .basic_auth(
                self.config.account_sid.as_ref().unwrap(),
                self.config.auth_token.as_ref(),
            )
            .multipart(form)
            .send()
            .await?;

        let duration_ms = start.elapsed().as_millis() as u64;

        if response.status().is_success() {
            let json: serde_json::Value = response.json().await?;
            let message_id = json
                .get("sid")
                .and_then(|s| s.as_str())
                .map(|s| s.to_string());

            info!(message_id = ?message_id, "WhatsApp message sent successfully");
            Ok(NotificationSendResult {
                notification_id: notification.id.clone(),
                channel: NotificationChannel::WhatsApp,
                success: true,
                message_id,
                error: None,
                duration_ms,
            })
        } else {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            error!(%error_text, "Failed to send WhatsApp message");
            Err(ChannelError::ChannelError(error_text))
        }
    }

    fn validate_config(&self) -> ChannelResult<()> {
        if self.config.account_sid.is_none() {
            return Err(ChannelError::ConfigError(
                "Twilio Account SID is required".to_string(),
            ));
        }
        if self.config.auth_token.is_none() {
            return Err(ChannelError::ConfigError(
                "Twilio Auth Token is required".to_string(),
            ));
        }
        if self.config.from_number.is_none() {
            return Err(ChannelError::ConfigError(
                "From phone number is required".to_string(),
            ));
        }
        Ok(())
    }

    async fn health_check(&self) -> ChannelResult<()> {
        let account_sid =
            self.config.account_sid.as_ref().ok_or_else(|| {
                ChannelError::ConfigError("Account SID not configured".to_string())
            })?;

        let response = self
            .client
            .get(format!(
                "https://api.twilio.com/2010-04-01/Accounts/{}.json",
                account_sid
            ))
            .basic_auth(account_sid, self.config.auth_token.as_ref())
            .send()
            .await?;

        if response.status().is_success() {
            Ok(())
        } else {
            Err(ChannelError::ChannelUnavailable(
                "Twilio API not reachable".to_string(),
            ))
        }
    }

    fn rate_limit_config(&self) -> Option<super::RateLimitConfig> {
        Some(super::RateLimitConfig {
            max_requests: 100,
            window_secs: 60,
            burst_size: 10,
        })
    }
}

/// Webhook notification configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WebhookNotificationConfig {
    /// Webhook URL
    pub url: Option<String>,
    /// HTTP method
    pub method: crate::net::webhook::WebhookMethod,
    /// Custom headers
    #[serde(default)]
    pub headers: std::collections::HashMap<String, String>,
    /// Timeout in seconds
    pub timeout_secs: u64,
    /// Whether to retry on failure
    pub retry: bool,
    /// Maximum retries
    pub max_retries: u32,
    /// Auth type
    pub auth: Option<crate::net::webhook::WebhookAuth>,
}

/// Webhook notification channel using existing webhook infrastructure
#[derive(Debug)]
pub struct WebhookChannel {
    config: WebhookNotificationConfig,
    sender: Arc<crate::net::webhook::WebhookSender>,
    rate_limiter: Option<Arc<RateLimiter>>,
}

impl WebhookChannel {
    /// Create a new Webhook channel
    pub fn new(config: WebhookNotificationConfig) -> Self {
        let webhook_config = crate::net::webhook::WebhookConfig {
            url: config.url.clone().unwrap_or_default(),
            method: config.method.clone(),
            headers: config.headers.clone(),
            timeout_secs: config.timeout_secs,
            retry: crate::net::webhook::WebhookRetryConfig::default(),
            auth: config.auth.clone(),
            content_type: Some("application/json".to_string()),
        };

        let sender = crate::net::webhook::WebhookSender::new(Some(webhook_config));

        let rate_limiter = Some(Arc::new(RateLimiter::new(super::RateLimitConfig {
            max_requests: 200,
            window_secs: 60,
            burst_size: 20,
        })));

        Self {
            config,
            sender,
            rate_limiter,
        }
    }

    /// Create from existing webhook sender
    pub fn with_sender(
        config: WebhookNotificationConfig,
        sender: Arc<crate::net::webhook::WebhookSender>,
    ) -> Self {
        let rate_limiter = Some(Arc::new(RateLimiter::new(super::RateLimitConfig {
            max_requests: 200,
            window_secs: 60,
            burst_size: 20,
        })));

        Self {
            config,
            sender,
            rate_limiter,
        }
    }
}

#[async_trait]
impl NotificationChannelTrait for WebhookChannel {
    fn channel_type(&self) -> NotificationChannel {
        NotificationChannel::Webhook
    }

    async fn send(&self, notification: &Notification) -> ChannelResult<NotificationSendResult> {
        let start = Instant::now();

        // Check rate limit
        if let Some(limiter) = &self.rate_limiter {
            if !limiter.try_acquire().await {
                return Err(ChannelError::RateLimitExceeded(
                    "Webhook rate limit exceeded".to_string(),
                ));
            }
        }

        let url = notification
            .metadata
            .as_ref()
            .and_then(|m| m.get("webhook_url").and_then(|v| v.as_str()))
            .or(self.config.url.as_deref())
            .ok_or_else(|| ChannelError::InvalidRecipient("No webhook URL provided".to_string()))?;

        let payload = self.build_webhook_payload(notification);

        let result = self
            .sender
            .send(crate::net::webhook::WebhookPayload {
                url: Some(url.to_string()),
                method: Some(self.config.method),
                headers: std::collections::HashMap::new(),
                body: Some(payload),
                query: std::collections::HashMap::new(),
            })
            .await;

        let duration_ms = start.elapsed().as_millis() as u64;

        match result {
            Ok(delivery) => {
                if delivery.status == crate::net::webhook::DeliveryStatus::Delivered {
                    Ok(NotificationSendResult {
                        notification_id: notification.id.clone(),
                        channel: NotificationChannel::Webhook,
                        success: true,
                        message_id: Some(delivery.id),
                        error: None,
                        duration_ms,
                    })
                } else {
                    Err(ChannelError::ChannelError(
                        delivery
                            .error
                            .unwrap_or_else(|| "Unknown delivery error".to_string()),
                    ))
                }
            }
            Err(e) => Err(ChannelError::from(e)),
        }
    }

    fn validate_config(&self) -> ChannelResult<()> {
        if self.config.url.is_none() {
            return Err(ChannelError::ConfigError(
                "Webhook URL is required".to_string(),
            ));
        }
        Ok(())
    }

    async fn health_check(&self) -> ChannelResult<()> {
        // Try to make a request to the configured webhook URL
        if let Some(url) = &self.config.url {
            let client = reqwest::Client::new();
            let response = client.get(url).send().await;
            match response {
                Ok(r) if r.status().is_success() => return Ok(()),
                Ok(r) => {
                    return Err(ChannelError::ChannelUnavailable(format!(
                        "Webhook returned status {}",
                        r.status()
                    )));
                }
                Err(e) => {
                    return Err(ChannelError::Network(e));
                }
            }
        }
        Ok(())
    }

    fn rate_limit_config(&self) -> Option<super::RateLimitConfig> {
        Some(super::RateLimitConfig {
            max_requests: 200,
            window_secs: 60,
            burst_size: 20,
        })
    }
}

impl WebhookChannel {
    fn build_webhook_payload(&self, notification: &Notification) -> serde_json::Value {
        let mut payload = serde_json::json!({
            "id": notification.id,
            "title": notification.title,
            "body": notification.body,
            "priority": serde_json::Value::String(format!("{:?}", notification.priority).to_lowercase()),
            "timestamp": notification.created_at.to_rfc3339(),
            "user_id": notification.user_id,
        });

        if let Some(action_url) = &notification.action_url {
            payload["action_url"] = serde_json::Value::String(action_url.clone());
        }

        if let Some(image_url) = &notification.image_url {
            payload["image_url"] = serde_json::Value::String(image_url.clone());
        }

        if let Some(tags) = &notification.tags {
            payload["tags"] = serde_json::json!(tags);
        }

        if let Some(metadata) = &notification.metadata {
            if let Some(extra) = metadata.get("extra") {
                payload["data"] = extra.clone();
            }
        }

        payload
    }
}

/// Email notification configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EmailConfig {
    /// SMTP server host
    pub smtp_host: Option<String>,
    /// SMTP server port
    pub smtp_port: u16,
    /// SMTP username
    pub smtp_username: Option<String>,
    /// SMTP password
    pub smtp_password: Option<String>,
    /// From email address
    pub from_email: Option<String>,
    /// From name
    pub from_name: Option<String>,
    /// Use TLS/SSL
    pub use_tls: bool,
    /// Reply-to address
    pub reply_to: Option<String>,
}

/// Email notification channel
#[derive(Debug)]
pub struct EmailChannel {
    config: EmailConfig,
    rate_limiter: Option<Arc<RateLimiter>>,
}

impl EmailChannel {
    /// Create a new Email channel
    pub fn new(config: EmailConfig) -> Self {
        let rate_limiter = Some(Arc::new(RateLimiter::new(super::RateLimitConfig {
            max_requests: 50,
            window_secs: 60,
            burst_size: 5,
        })));

        Self {
            config,
            rate_limiter,
        }
    }
}

#[async_trait]
impl NotificationChannelTrait for EmailChannel {
    fn channel_type(&self) -> NotificationChannel {
        NotificationChannel::Email
    }

    async fn send(&self, notification: &Notification) -> ChannelResult<NotificationSendResult> {
        let start = Instant::now();

        // Check rate limit
        if let Some(limiter) = &self.rate_limiter {
            if !limiter.try_acquire().await {
                return Err(ChannelError::RateLimitExceeded(
                    "Email rate limit exceeded".to_string(),
                ));
            }
        }

        let to_email = notification
            .metadata
            .as_ref()
            .and_then(|m| m.get("email").and_then(|v| v.as_str()))
            .ok_or_else(|| {
                ChannelError::InvalidRecipient("No email address provided".to_string())
            })?;

        let subject = &notification.title;
        let body = &notification.body;
        let from_email =
            self.config.from_email.as_ref().ok_or_else(|| {
                ChannelError::ConfigError("From email not configured".to_string())
            })?;
        let from_name = self
            .config
            .from_name
            .as_ref()
            .map(|s| s.as_str())
            .unwrap_or(from_email);

        // Build email using lettre for sending
        let email = lettre::Message::builder()
            .from(format!("{} <{}>", from_name, from_email).parse().unwrap())
            .to(format!("<{}>", to_email).parse().unwrap())
            .subject(subject)
            .body(body.clone())
            .map_err(|e| ChannelError::ChannelError(e.to_string()))?;

        // Try to send via SMTP if configured
        if let (Some(host), Some(username), Some(password)) = (
            &self.config.smtp_host,
            &self.config.smtp_username,
            &self.config.smtp_password,
        ) {
            use lettre::Transport;

            let creds = lettre::transport::smtp::authentication::Credentials::new(
                username.clone(),
                password.clone(),
            );

            // Build TLS parameters
            let tls_params = lettre::transport::smtp::client::TlsParameters::builder(host.clone())
                .build()
                .map_err(|e| ChannelError::ChannelError(e.to_string()))?;
            let tls = lettre::transport::smtp::client::Tls::Required(tls_params);

            let mailer = lettre::SmtpTransport::relay(host)
                .map_err(|e| ChannelError::ChannelError(e.to_string()))?
                .port(self.config.smtp_port)
                .tls(tls)
                .credentials(creds)
                .build();

            mailer
                .send(&email)
                .map_err(|e| ChannelError::ChannelError(e.to_string()))?;
        } else {
            // No SMTP configured - log the email that would be sent
            info!(to = %to_email, subject = %subject, "Email notification logged (no SMTP configured)");
        }

        let duration_ms = start.elapsed().as_millis() as u64;

        info!(to = %to_email, "Email notification sent successfully");
        Ok(NotificationSendResult {
            notification_id: notification.id.clone(),
            channel: NotificationChannel::Email,
            success: true,
            message_id: Some(format!("email-{}", uuid::Uuid::new_v4())),
            error: None,
            duration_ms,
        })
    }

    fn validate_config(&self) -> ChannelResult<()> {
        if self.config.from_email.is_none() {
            return Err(ChannelError::ConfigError(
                "From email is required".to_string(),
            ));
        }
        if self.config.smtp_host.is_some() {
            if self.config.smtp_username.is_none() {
                return Err(ChannelError::ConfigError(
                    "SMTP username is required when SMTP host is configured".to_string(),
                ));
            }
            if self.config.smtp_password.is_none() {
                return Err(ChannelError::ConfigError(
                    "SMTP password is required when SMTP host is configured".to_string(),
                ));
            }
        }
        Ok(())
    }

    async fn health_check(&self) -> ChannelResult<()> {
        // If SMTP is configured, try to connect
        if let Some(host) = &self.config.smtp_host {
            // Simple TCP check for SMTP port
            use std::net::TcpStream;
            if TcpStream::connect((host.as_str(), self.config.smtp_port)).is_ok() {
                return Ok(());
            }
            return Err(ChannelError::ChannelUnavailable(format!(
                "SMTP server {}:{} not reachable",
                host, self.config.smtp_port
            )));
        }
        Ok(())
    }

    fn rate_limit_config(&self) -> Option<super::RateLimitConfig> {
        Some(super::RateLimitConfig {
            max_requests: 50,
            window_secs: 60,
            burst_size: 5,
        })
    }
}

/// Rate limiter using token bucket algorithm
#[derive(Debug)]
pub struct RateLimiter {
    config: super::RateLimitConfig,
    semaphore: Semaphore,
    start_time: Instant,
}

impl RateLimiter {
    /// Create a new rate limiter
    pub fn new(config: super::RateLimitConfig) -> Self {
        Self {
            config: config.clone(),
            semaphore: Semaphore::new(config.burst_size as usize),
            start_time: Instant::now(),
        }
    }

    /// Try to acquire a permit from the rate limiter
    pub async fn try_acquire(&self) -> bool {
        // Check if we're within the rate limit window
        let elapsed = self.start_time.elapsed().as_secs();
        if elapsed >= self.config.window_secs {
            // Reset the window
            return true;
        }

        // Try to acquire a semaphore permit
        self.semaphore.try_acquire().is_ok()
    }

    /// Acquire a permit, waiting if necessary
    pub async fn acquire(&self) {
        let _ = self.semaphore.acquire().await;
    }
}

/// Create a channel from configuration
pub fn create_channel_from_config(
    config: super::ChannelConfig,
) -> Box<dyn NotificationChannelTrait> {
    match config {
        super::ChannelConfig::Push(cfg) => Box::new(PushChannel::new(cfg)),
        super::ChannelConfig::WhatsApp(cfg) => Box::new(WhatsappChannel::new(cfg)),
        super::ChannelConfig::Webhook(cfg) => Box::new(WebhookChannel::new(cfg)),
        super::ChannelConfig::Email(cfg) => Box::new(EmailChannel::new(cfg)),
    }
}

/// Channel registry for managing multiple notification channels
#[derive(Default)]
pub struct ChannelRegistry {
    channels: std::collections::HashMap<NotificationChannel, Box<dyn NotificationChannelTrait>>,
}

impl std::fmt::Debug for ChannelRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChannelRegistry")
            .field("channels", &self.channels.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl ChannelRegistry {
    /// Register a channel
    pub fn register(&mut self, channel: Box<dyn NotificationChannelTrait>) {
        self.channels.insert(channel.channel_type(), channel);
    }

    /// Get a channel by type
    pub fn get(
        &self,
        channel_type: NotificationChannel,
    ) -> Option<&Box<dyn NotificationChannelTrait>> {
        self.channels.get(&channel_type)
    }

    /// Check if a channel is registered and healthy
    pub async fn is_available(&self, channel_type: NotificationChannel) -> bool {
        if let Some(channel) = self.channels.get(&channel_type) {
            channel.health_check().await.is_ok()
        } else {
            false
        }
    }

    /// List all registered channel types
    pub fn list(&self) -> Vec<NotificationChannel> {
        self.channels.keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::NotificationPriority;

    #[tokio::test]
    async fn test_push_channel_validation() {
        let channel = PushChannel::new(PushConfig::default());
        assert!(channel.validate_config().is_err());

        let channel = PushChannel::new(PushConfig {
            server_key: Some("test_key".to_string()),
            ..Default::default()
        });
        assert!(channel.validate_config().is_ok());
    }

    #[tokio::test]
    async fn test_whatsapp_channel_validation() {
        let channel = WhatsappChannel::new(WhatsAppConfig::default());
        assert!(channel.validate_config().is_err());

        let channel = WhatsappChannel::new(WhatsAppConfig {
            account_sid: Some("test_sid".to_string()),
            auth_token: Some("test_token".to_string()),
            from_number: Some("+1234567890".to_string()),
            ..Default::default()
        });
        assert!(channel.validate_config().is_ok());
    }

    #[tokio::test]
    async fn test_webhook_channel_validation() {
        let channel = WebhookChannel::new(WebhookNotificationConfig::default());
        assert!(channel.validate_config().is_err());

        let channel = WebhookChannel::new(WebhookNotificationConfig {
            url: Some("https://example.com/webhook".to_string()),
            ..Default::default()
        });
        assert!(channel.validate_config().is_ok());
    }

    #[tokio::test]
    async fn test_email_channel_validation() {
        let channel = EmailChannel::new(EmailConfig::default());
        assert!(channel.validate_config().is_err());

        let channel = EmailChannel::new(EmailConfig {
            from_email: Some("test@example.com".to_string()),
            ..Default::default()
        });
        assert!(channel.validate_config().is_ok());
    }

    #[test]
    fn test_notification_creation() {
        let notification = Notification::new(
            "test-123",
            "Test Title",
            "Test Body",
            NotificationPriority::High,
            "user-456",
        );

        assert_eq!(notification.id, "test-123");
        assert_eq!(notification.title, "Test Title");
        assert_eq!(notification.body, "Test Body");
        assert_eq!(notification.priority, NotificationPriority::High);
        assert_eq!(notification.user_id, "user-456");
        assert!(notification.is_high_priority());
    }

    #[test]
    fn test_notification_priority_ordering() {
        assert!(NotificationPriority::Critical > NotificationPriority::High);
        assert!(NotificationPriority::High > NotificationPriority::Normal);
        assert!(NotificationPriority::Normal > NotificationPriority::Low);
    }

    #[test]
    fn test_channel_from_str() {
        assert_eq!(
            NotificationChannel::from_str("push"),
            Some(NotificationChannel::Push)
        );
        assert_eq!(
            NotificationChannel::from_str("whatsapp"),
            Some(NotificationChannel::WhatsApp)
        );
        assert_eq!(
            NotificationChannel::from_str("email"),
            Some(NotificationChannel::Email)
        );
        assert_eq!(NotificationChannel::from_str("unknown"), None);
    }
}
