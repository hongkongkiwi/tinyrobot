//! Signal channel plugin.
//!
//! Implements Signal messaging via signal-cli REST API.
//! Requires signal-cli-rest-api (https://github.com/bbernhard/signal-cli-rest-api) running.
//!
//! # Setup
//! 1. Install signal-cli-rest-api (Docker recommended)
//! 2. Register/link your Signal number
//! 3. Configure the service URL in tinyrobot config
//!
//! # Authentication
//! The signal-cli-rest-api typically doesn't require authentication on localhost,
//! but can be configured with basic auth if exposed externally.

use serde::{Deserialize, Serialize};
use std::time::Duration;
use uuid::Uuid;

use crate::plugins::{
    BindingError, ChannelCapabilities, ChannelInfo, ChannelPluginInstance, DeliveryResult,
    OutboundContext,
};

/// Signal REST API error response
#[derive(Debug, Deserialize)]
struct SignalError {
    error: String,
}

/// Send message request body
#[derive(Debug, Serialize)]
struct SendMessageRequest {
    message: String,
    number: String,
    recipients: Vec<String>,
}

/// Send media request body
#[derive(Debug, Serialize)]
struct SendMediaRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    number: String,
    recipients: Vec<String>,
    base64_attachments: Vec<String>,
}

/// Signal channel plugin
pub struct SignalChannel {
    /// Signal REST API service URL
    service_url: String,
    /// Phone number of the Signal account
    phone_number: String,
    /// HTTP client
    http_client: reqwest::Client,
    /// Optional basic auth username
    auth_username: Option<String>,
    /// Optional basic auth password
    auth_password: Option<String>,
}

impl SignalChannel {
    /// Create a new Signal channel.
    pub fn new(service_url: String, phone_number: String) -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            service_url: service_url.trim_end_matches('/').to_string(),
            phone_number,
            http_client,
            auth_username: None,
            auth_password: None,
        }
    }

    /// Set basic authentication credentials
    pub fn with_auth(mut self, username: String, password: String) -> Self {
        self.auth_username = Some(username);
        self.auth_password = Some(password);
        self
    }

    /// Get the Signal account info
    async fn get_account_info(&self) -> Result<serde_json::Value, BindingError> {
        let url = format!("{}/v1/about", self.service_url);

        let mut request = self.http_client.get(&url);

        // Add basic auth if configured
        if let (Some(username), Some(password)) = (&self.auth_username, &self.auth_password) {
            request = request.basic_auth(username, Some(password));
        }

        let response = request
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;
            Ok(json)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(BindingError::CallError(format!(
                "Signal API error {}: {}",
                status, text
            )))
        }
    }

    /// Send a text message via Signal
    async fn send_signal_message(
        &self,
        recipient: &str,
        message: &str,
    ) -> Result<String, BindingError> {
        let url = format!("{}/v2/send", self.service_url);

        let body = SendMessageRequest {
            message: message.to_string(),
            number: self.phone_number.clone(),
            recipients: vec![recipient.to_string()],
        };

        let mut request = self
            .http_client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);

        // Add basic auth if configured
        if let (Some(username), Some(password)) = (&self.auth_username, &self.auth_password) {
            request = request.basic_auth(username, Some(password));
        }

        let response = request
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;

            // Signal REST API returns timestamp as message identifier
            let timestamp = json
                .get("timestamp")
                .and_then(|v| v.as_i64())
                .map(|ts| ts.to_string())
                .unwrap_or_else(|| Uuid::new_v4().to_string());

            Ok(timestamp)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            // Try to parse Signal error
            if let Ok(sig_err) = serde_json::from_str::<SignalError>(&text) {
                Err(BindingError::CallError(format!(
                    "Signal error {}: {}",
                    status, sig_err.error
                )))
            } else {
                Err(BindingError::CallError(format!(
                    "Signal API error {}: {}",
                    status, text
                )))
            }
        }
    }

    /// Send a media message via Signal
    async fn send_signal_media(
        &self,
        recipient: &str,
        message: Option<&str>,
        media_urls: &[String],
    ) -> Result<String, BindingError> {
        // First, we need to download the media and convert to base64
        let mut base64_attachments = Vec::new();

        for url in media_urls {
            match self.download_and_encode_media(url).await {
                Ok(base64) => base64_attachments.push(base64),
                Err(e) => {
                    tracing::warn!("Failed to download media from {}: {}", url, e);
                }
            }
        }

        if base64_attachments.is_empty() {
            // Fall back to text-only message if no media could be downloaded
            if let Some(msg) = message {
                return self.send_signal_message(recipient, msg).await;
            } else {
                return Err(BindingError::CallError(
                    "No media could be downloaded and no message text provided".to_string(),
                ));
            }
        }

        let url = format!("{}/v2/send", self.service_url);

        let body = SendMediaRequest {
            message: message.map(|s| s.to_string()),
            number: self.phone_number.clone(),
            recipients: vec![recipient.to_string()],
            base64_attachments,
        };

        let mut request = self
            .http_client
            .post(&url)
            .header("Content-Type", "application/json")
            .json(&body);

        // Add basic auth if configured
        if let (Some(username), Some(password)) = (&self.auth_username, &self.auth_password) {
            request = request.basic_auth(username, Some(password));
        }

        let response = request
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("HTTP request failed: {}", e)))?;

        if response.status().is_success() {
            let json: serde_json::Value = response
                .json()
                .await
                .map_err(|e| BindingError::CallError(format!("Failed to parse response: {}", e)))?;

            let timestamp = json
                .get("timestamp")
                .and_then(|v| v.as_i64())
                .map(|ts| ts.to_string())
                .unwrap_or_else(|| Uuid::new_v4().to_string());

            Ok(timestamp)
        } else {
            let status = response.status();
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            if let Ok(sig_err) = serde_json::from_str::<SignalError>(&text) {
                Err(BindingError::CallError(format!(
                    "Signal error {}: {}",
                    status, sig_err.error
                )))
            } else {
                Err(BindingError::CallError(format!(
                    "Signal API error {}: {}",
                    status, text
                )))
            }
        }
    }

    /// Download media from URL and encode as base64
    async fn download_and_encode_media(&self, url: &str) -> Result<String, BindingError> {
        let response = self
            .http_client
            .get(url)
            .send()
            .await
            .map_err(|e| BindingError::CallError(format!("Failed to download media: {}", e)))?;

        if !response.status().is_success() {
            return Err(BindingError::CallError(format!(
                "Failed to download media: HTTP {}",
                response.status()
            )));
        }

        let bytes = response
            .bytes()
            .await
            .map_err(|e| BindingError::CallError(format!("Failed to read media bytes: {}", e)))?;

        // Check size limit (100MB for Signal)
        if bytes.len() > 100 * 1024 * 1024 {
            return Err(BindingError::CallError(
                "Media file too large (max 100MB for Signal)".to_string(),
            ));
        }

        Ok(base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            &bytes,
        ))
    }

    /// Check if the Signal service is available
    pub async fn health_check(&self) -> Result<bool, BindingError> {
        match self.get_account_info().await {
            Ok(info) => {
                tracing::info!("Signal service available: {:?}", info.get("version"));
                Ok(true)
            }
            Err(e) => {
                tracing::warn!("Signal service health check failed: {}", e);
                Ok(false)
            }
        }
    }
}

impl Default for SignalChannel {
    fn default() -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("Failed to create HTTP client");

        Self {
            service_url: "http://localhost:8080".to_string(),
            phone_number: "+1234567890".to_string(),
            http_client,
            auth_username: None,
            auth_password: None,
        }
    }
}

impl ChannelPluginInstance for SignalChannel {
    fn get_info(&self) -> Result<ChannelInfo, BindingError> {
        Ok(ChannelInfo {
            id: "signal".to_string(),
            label: "Signal".to_string(),
            selection_label: "Signal Channel".to_string(),
            docs_path: "".to_string(),
            blurb: "Signal messaging via signal-cli REST API".to_string(),
            order: 45,
        })
    }

    fn get_capabilities(&self) -> Result<ChannelCapabilities, BindingError> {
        Ok(ChannelCapabilities {
            media: true,
            polls: false,
            reactions: true,
            edit: false, // Signal doesn't support editing messages
            unsend: true,
            threads: false, // Signal has replies but not threads in the same way
            ..Default::default()
        })
    }

    fn send_text(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        // Create a tokio runtime for async execution in sync context
        let rt = tokio::runtime::Handle::try_current()
            .map_err(|e| BindingError::CallError(format!("No async runtime: {}", e)))?;

        let message_id = rt.block_on(self.send_signal_message(&ctx.to, &ctx.text))?;

        tracing::info!(
            channel = "signal",
            to = %ctx.to,
            message_id = %message_id,
            "[signal] Sent message"
        );

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(message_id),
            error: None,
            retryable: false,
            conversation_id: Some(ctx.to.clone()),
            to_jid: Some(format!("{}@signal", ctx.to)),
            poll_id: None,
        })
    }

    fn send_media(&self, ctx: OutboundContext) -> Result<DeliveryResult, BindingError> {
        let rt = tokio::runtime::Handle::try_current()
            .map_err(|e| BindingError::CallError(format!("No async runtime: {}", e)))?;

        let media_urls: Vec<String> = ctx
            .media_url
            .as_ref()
            .map(|url| vec![url.clone()])
            .unwrap_or_default();

        let message = if ctx.text.is_empty() {
            None
        } else {
            Some(ctx.text.as_str())
        };

        let message_id = rt.block_on(self.send_signal_media(&ctx.to, message, &media_urls))?;

        tracing::info!(
            channel = "signal",
            to = %ctx.to,
            message_id = %message_id,
            "[signal] Sent media message"
        );

        Ok(DeliveryResult {
            ok: true,
            message_id: Some(message_id),
            error: None,
            retryable: false,
            conversation_id: Some(ctx.to.clone()),
            to_jid: Some(format!("{}@signal", ctx.to)),
            poll_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_signal_get_info() {
        let ch = SignalChannel::default();
        let info = ch.get_info().unwrap();
        assert_eq!(info.id, "signal");
        assert_eq!(info.label, "Signal");
    }

    #[test]
    fn test_signal_get_capabilities() {
        let ch = SignalChannel::default();
        let caps = ch.get_capabilities().unwrap();
        assert!(caps.media);
        assert!(caps.reactions);
        assert!(caps.unsend);
        assert!(!caps.edit); // Signal doesn't support editing
        assert!(!caps.polls); // Signal doesn't have native polls
        assert!(!caps.threads);
    }

    #[test]
    fn test_signal_custom_service_url() {
        let ch = SignalChannel::new(
            "https://signal-api.example.com".to_string(),
            "+441234567890".to_string(),
        );
        assert_eq!(ch.service_url, "https://signal-api.example.com");
        assert_eq!(ch.phone_number, "+441234567890");
    }

    #[test]
    fn test_signal_with_auth() {
        let ch = SignalChannel::new(
            "http://localhost:8080".to_string(),
            "+1234567890".to_string(),
        )
        .with_auth("admin".to_string(), "secret".to_string());

        assert_eq!(ch.auth_username, Some("admin".to_string()));
        assert_eq!(ch.auth_password, Some("secret".to_string()));
    }
}
